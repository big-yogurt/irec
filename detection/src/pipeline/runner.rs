use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Semaphore;

use crate::auth::ApiKeyService;
use crate::config::{CameraConfig, Settings, Thresholds};
use crate::detector::{ModelRuntime, accel_providers};
use crate::error::Result;
use crate::preview::Preview;
use crate::repository::Repository;
use crate::sources::{CamStream, CameraControl};
use crate::ws::CodeServer;

use super::worker::Worker;
use super::{Shared, Stats};

pub struct Pipeline {
    settings: Settings,
    repository: Option<Arc<Repository>>,
    /// Сервис ключей для авторизации WebSocket-клиентов.
    keys: Option<Arc<ApiKeyService>>,
    models: Arc<ModelRuntime>,
    camera_control: Arc<CameraControl>,
    stats: Arc<Stats>,
    thresholds: Arc<std::sync::Mutex<Thresholds>>,
}

impl Pipeline {
    pub fn new(settings: &Settings) -> Result<Self> {
        Ok(Self::with_models(
            settings,
            Arc::new(ModelRuntime::new(settings.detection.clone())?),
        ))
    }

    pub async fn start(settings: &Settings, repo: &Repository) -> Result<Self> {
        let models = ModelRuntime::start(settings.detection.clone(), repo).await?;
        Ok(Self::with_models(settings, models))
    }

    fn with_models(settings: &Settings, models: Arc<ModelRuntime>) -> Self {
        Self {
            settings: settings.clone(),
            repository: None,
            keys: None,
            models,
            camera_control: Arc::new(CameraControl::default()),
            stats: Arc::new(Stats::default()),
            thresholds: Arc::new(std::sync::Mutex::new(Thresholds {
                confidence: settings.detection.confidence_threshold,
                sharpness: settings.detection.blur_threshold,
                version: 1,
            })),
        }
    }

    /// Подключить репозиторий журнала (вызывается после инициализации БД).
    pub fn set_repository(&mut self, repo: Arc<Repository>) {
        self.repository = Some(repo);
    }

    /// Подключить сервис ключей для авторизации WebSocket-клиентов.
    pub fn set_keys(&mut self, keys: Arc<ApiKeyService>) {
        self.keys = Some(keys);
    }

    pub fn models(&self) -> Arc<ModelRuntime> {
        self.models.clone()
    }

    pub fn camera_control(&self) -> Arc<CameraControl> {
        self.camera_control.clone()
    }

    pub fn stats(&self) -> Arc<Stats> {
        self.stats.clone()
    }

    pub fn set_thresholds(&mut self, thresholds: Arc<std::sync::Mutex<Thresholds>>) {
        self.thresholds = thresholds;
    }

    pub async fn run(self, streams: Vec<CamStream>) -> Result<()> {
        self.run_until(streams, std::future::pending()).await
    }

    pub async fn run_until(
        self,
        streams: Vec<CamStream>,
        shutdown: impl Future<Output = ()>,
    ) -> Result<()> {
        tokio::pin!(shutdown);
        tracing::info!(
            cameras = streams.len(),
            cold_fps = self.settings.pipeline.cold_fps,
            hot_fps = self.settings.pipeline.hot_fps,
            accel = ?accel_providers(),
            "pipeline starting"
        );

        let shared = Arc::new(Shared {
            cameras: self.camera_control.clone(),
            server: CodeServer::start(&self.settings.websocket, self.keys.clone()).await?,
            preview: Preview::new(self.settings.preview),
            stats: self.stats.clone(),
            localization_alerts: super::alerts::LocalizationAlerts::new(
                Duration::from_secs(self.settings.monitoring.localization_window_secs),
                self.settings.monitoring.localization_failure_count,
            ),
            recovery_slots: Arc::new(Semaphore::new(self.settings.restore_service.max_concurrent)),
        });

        let stored_cameras = match &self.repository {
            Some(repo) => repo.list_cameras().await.unwrap_or_default(),
            None => Vec::new(),
        };
        let mut handles = Vec::with_capacity(streams.len());
        for stream in streams {
            let camera = self
                .settings
                .cameras
                .iter()
                .find(|camera| camera.id() == stream.id)
                .ok_or_else(|| crate::error::AppError::Config("missing camera profile".into()))?;
            handles.push(
                self.start_worker(stream, camera, &stored_cameras, &shared)
                    .await?,
            );
        }
        if let Some(repo) = &self.repository {
            let mut active: std::collections::HashSet<String> = self
                .settings
                .cameras
                .iter()
                .map(|camera| camera.id().to_owned())
                .collect();
            let mut sources = std::collections::HashMap::new();
            let mut refresh = tokio::time::interval(Duration::from_secs(3));
            refresh.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    _ = &mut shutdown => break,
                    _ = refresh.tick() => {}
                }
                let Ok(profiles) = repo.source_addresses().await else {
                    continue;
                };
                // Drop the capture handle when an API source is deactivated.
                // This releases exclusive V4L2 devices for other applications.
                sources.retain(|id, _| {
                    let keep = profiles.iter().any(|(key, _, _)| key == id);
                    if !keep {
                        active.remove(id);
                    }
                    keep
                });
                handles.retain(|worker| !worker.is_finished());
                for (id, kind, address) in profiles {
                    if active.contains(&id) {
                        continue;
                    }
                    let Some(camera) = CameraConfig::from_address(&id, &kind, &address) else {
                        tracing::warn!(camera = %id, "invalid saved source");
                        continue;
                    };
                    let Ok(records) = repo.list_cameras().await else {
                        continue;
                    };
                    let (streams, source) =
                        crate::sources::Cameras::single(&camera)?.spawn(&self.settings.pipeline);
                    for stream in streams {
                        handles.push(
                            self.start_worker(stream, &camera, &records, &shared)
                                .await?,
                        );
                    }
                    active.insert(id.clone());
                    sources.insert(id, source);
                }
            }
        }

        for handle in handles {
            let _ = handle.await;
        }

        tracing::info!("all camera streams closed, pipeline finished");
        Ok(())
    }

    async fn start_worker(
        &self,
        stream: CamStream,
        camera: &CameraConfig,
        stored_cameras: &[crate::repository::CameraRecord],
        shared: &Arc<Shared>,
    ) -> Result<tokio::task::JoinHandle<()>> {
        let (kind, timeout_ms) = match camera {
            CameraConfig::Rtsp(config) => ("rtsp", config.read_timeout_ms),
            CameraConfig::Usb(_) => ("usb", 5000),
            CameraConfig::Demo { .. } => ("demo", 5000),
            CameraConfig::Gige(config) => ("gige", config.read_timeout_ms),
        };
        self.camera_control.add_source(
            &stream.id,
            Duration::from_millis(timeout_ms),
            stored_cameras
                .iter()
                .find(|saved| saved.external_id == stream.id),
        );
        if let Some(repo) = &self.repository
            && let Err(error) = repo.ensure_camera_source(&stream.id, kind).await
        {
            tracing::warn!(camera = %stream.id, %error, "camera registration unavailable");
        }
        let worker = Worker::new(
            &self.settings,
            shared.clone(),
            stream.pace,
            self.repository.clone(),
            self.models.clone(),
            kind,
            self.thresholds.clone(),
        )?;
        Ok(tokio::spawn(worker.run(
            stream.frames,
            self.camera_control.clone(),
            stream.id,
        )))
    }
}
