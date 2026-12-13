use std::sync::Arc;

use rdm_vision::api::{AppState, Inner, Thresholds, build_router};
use rdm_vision::auth::ApiKeyService;
use rdm_vision::config::Settings;
use rdm_vision::pipeline::Pipeline;
use rdm_vision::repository::Repository;
use rdm_vision::sources::Cameras;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    let config_path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "config.json".into());
    let (settings, created) = Settings::load(&config_path)?;

    if created {
        tracing::info!(path = %config_path, "wrote initial configuration");
    }

    tracing::info!(path = %config_path, cameras = settings.cameras.len(), "config loaded");

    // Копии полей конфигурации для фоновых задач (settings целиком
    // перемещается в пайплайн и камеры).
    let api_bind = settings.api.bind.clone();
    let db_url = settings.database.url.clone();
    let db_dir = settings.database.data_dir.clone();

    // Подключение к БД и инициализация репозитория журнала.
    // При недоступности БД сервис продолжает работать с локальным журналом.
    let repository = Arc::new(
        Repository::connect_with_diagnostics(&db_url, &db_dir, settings.diagnostics).await,
    );

    if let Err(error) = repository.reconcile_diagnostics_on_startup().await {
        tracing::warn!(%error, "diagnostic reconciliation deferred until next startup");
    }

    // HTTP API сервер.
    let keys = Arc::new(ApiKeyService::new(repository.pool_ref().cloned()));
    let defaults = Thresholds {
        confidence: settings.detection.confidence_threshold,
        sharpness: settings.detection.blur_threshold,
        version: 1,
    };
    let initial = repository
        .load_thresholds(defaults)
        .await
        .unwrap_or_else(|error| {
            tracing::warn!(%error, "using bootstrap thresholds until database is ready");
            defaults
        });
    let thresholds = Arc::new(std::sync::Mutex::new(initial));

    let mut pipeline = Pipeline::start(&settings, &repository).await?;
    let models = pipeline.models();

    if models.version().is_none() {
        tracing::warn!("waiting for model publication before processing frames");
    }
    let retry_models = models.clone();
    let backup = repository.pool_ref().cloned().map(|pool| {
        Arc::new(rdm_vision::backup::BackupService::new(
            pool,
            db_url.clone(),
            config_path.clone().into(),
            db_dir.clone().into(),
        ))
    });
    if let Some(service) = &backup
        && let Err(error) = service.interrupt_existing().await
    {
        tracing::warn!(%error, "backup startup reconciliation skipped");
    }

    let camera_control = pipeline.camera_control();
    if let Ok(overrides) = repository.list_camera_thresholds().await {
        for (camera, thresholds) in overrides {
            camera_control.update_thresholds(camera, thresholds);
        }
    }

    let app_state = Arc::new(AppState {
        inner: Arc::new(Inner {
            repository: Some(repository.clone()),
            keys: keys.clone(),
            thresholds: thresholds.clone(),
            models: Some(models.clone()),
            cameras: camera_control.clone(),
            backup,
            metrics: pipeline.stats(),
            training_root: std::path::PathBuf::from(&db_dir).join("training"),
            inspector: Some(Arc::new(rdm_vision::inspect::Inspector::new(
                &settings,
                models.clone(),
                thresholds.clone(),
            ))),
        }),
    });

    let training_task =
        rdm_vision::training::spawn(repository.clone(), std::path::PathBuf::from(&db_dir));
    let api_router = build_router(app_state);
    let listener = tokio::net::TcpListener::bind(&api_bind).await?;
    tracing::info!(bind = %api_bind, "api server listening");
    let mut api_handle = tokio::spawn(async move { axum::serve(listener, api_router).await });

    // Пайплайн обработки камер.
    let cameras = Cameras::from_settings(&settings)?;
    let (streams, handle) = cameras.spawn(&settings.pipeline);

    pipeline.set_repository(repository.clone());
    pipeline.set_keys(keys.clone());
    pipeline.set_thresholds(thresholds.clone());

    let (stop_pipeline, stopping) = tokio::sync::oneshot::channel::<()>();
    let mut pipeline_handle = tokio::spawn(async move {
        pipeline
            .run_until(streams, async {
                let _ = stopping.await;
            })
            .await
    });

    // Периодическая отправка событий из локального журнала в БД.
    let flush_repo = repository.clone();
    let recovery_expiry =
        (settings.restore_service.timeout_ms / 1000).min(i64::MAX as u64 - 60) as i64 + 60;
    let flush_handle = tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(30));
        loop {
            interval.tick().await;
            if let Err(error) = retry_models.retry_publication(&flush_repo).await {
                tracing::warn!(%error, "published model unavailable");
            }
            if let Ok(updated) = flush_repo.load_thresholds(defaults).await {
                let mut current = thresholds.lock().unwrap();
                if updated.version >= current.version {
                    *current = updated;
                }
            }
            if let Ok(overrides) = flush_repo.list_camera_thresholds().await {
                for (camera, thresholds) in overrides {
                    camera_control.update_thresholds(camera, thresholds);
                }
            }
            match flush_repo.flush_journal().await {
                Ok(_) => {
                    if let Err(error) = flush_repo.prune_diagnostics().await {
                        tracing::debug!(%error, "diagnostic cleanup skipped");
                    }
                    if let Err(error) = flush_repo.expire_recovery_pending(recovery_expiry).await {
                        tracing::debug!(%error, "recovery expiry skipped");
                    }
                }
                Err(error) => tracing::debug!(%error, "journal flush skipped"),
            }
        }
    });

    // Ожидание завершения: пайплайн или сигнал остановки.
    let result: anyhow::Result<()> = tokio::select! {
        result = &mut pipeline_handle => result.map_err(anyhow::Error::from)
            .and_then(|result| result.map_err(anyhow::Error::from)),
        result = &mut api_handle => result.map_err(anyhow::Error::from)
            .and_then(|result| result.map_err(anyhow::Error::from)),
        result = shutdown_signal() => result.map_err(anyhow::Error::from),
    };

    api_handle.abort();
    flush_handle.abort();
    training_task.abort();
    let _ = repository.interrupt_running_training().await;
    let _ = stop_pipeline.send(());
    handle.shutdown();
    // Wait for the last frame and recovery writes before Tokio drops the DB runtime.
    if !pipeline_handle.is_finished() {
        match tokio::time::timeout(std::time::Duration::from_secs(4), &mut pipeline_handle).await {
            Ok(joined) => joined??,
            Err(_) => {
                tracing::warn!("pipeline shutdown timed out");
                pipeline_handle.abort();
            }
        }
    }
    result
}

async fn shutdown_signal() -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut term = signal(SignalKind::terminate())?;
        tokio::select! {
            result = tokio::signal::ctrl_c() => result,
            _ = term.recv() => Ok(()),
        }
    }
    #[cfg(not(unix))]
    tokio::signal::ctrl_c().await
}
