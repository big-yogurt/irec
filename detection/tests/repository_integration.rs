//! Интеграционные тесты репозитория против одноразовой PostgreSQL.
//!
//! Запуск: TEST_DATABASE_URL=postgres://... cargo test --test repository_integration

use rdm_vision::repository::{
    CodeEncoding, Corners, DecodeAttempt, Repository, ScanEvent, ScanEventState, ScanFilter,
};

fn test_url() -> String {
    std::env::var("TEST_DATABASE_URL")
        .expect("set TEST_DATABASE_URL to an isolated database with all migrations applied")
}

async fn repo() -> Repository {
    Repository::connect(
        &test_url(),
        std::env::temp_dir().join(format!("irec-{}", uuid::Uuid::new_v4())),
    )
    .await
}

async fn ensure_camera(r: &Repository) -> i64 {
    r.upsert_camera("test-cam", "rtsp", "Тестовая камера", "")
        .await
        .unwrap()
}

#[tokio::test]
async fn record_event_and_read_back() {
    let r = repo().await;
    let cam_id = ensure_camera(&r).await;

    // Уникальный frame_index через время, чтобы тест не зависел от
    // состояния БД от предыдущих прогонов.
    let frame_index = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
        % 1_000_000;

    let mut event = ScanEvent {
        id: None,
        camera_id: cam_id,
        camera_external_id: None,
        frame_index,
        captured_at: 1700000000000,
        state: ScanEventState::Decoded,
        corners: Some(Corners {
            tl: [10.0, 20.0],
            tr: [110.0, 30.0],
            br: [105.0, 125.0],
            bl: [5.0, 115.0],
        }),
        code: Some("TEST-CODE".into()),
        code_encoding: Some(CodeEncoding::Utf8),
        code_bytes: None,
        code_hex: None,
        code_length: None,
        model_version: None,
        settings_version: None,
        recovery_request_id: None,
        duration_ms: Some(42),
        image_path: None,
        error_message: None,
    };

    r.record_event(&mut event).await.unwrap();
    assert!(event.id.is_some(), "идентификатор назначается до записи");

    let filter = ScanFilter {
        camera_external_id: Some("test-cam".into()),
        limit: Some(10),
        ..Default::default()
    };
    let events = r.list_events(&filter).await.unwrap();
    let found = events.iter().find(|e| e.frame_index == frame_index);
    assert!(
        found.is_some(),
        "событие должно быть найдено по unique frame_index"
    );
    assert_eq!(found.unwrap().code.as_deref(), Some("TEST-CODE"));
}

#[tokio::test]
async fn candidates_in_one_frame_are_distinct_and_replay_is_idempotent() {
    let r = repo().await;
    let camera = format!("multi-{}", uuid::Uuid::new_v4());
    let make = |code: &str| ScanEvent {
        id: None,
        camera_id: 0,
        camera_external_id: None,
        frame_index: 42,
        captured_at: 1700000001000,
        state: ScanEventState::Decoded,
        corners: None,
        code: Some(code.into()),
        code_encoding: Some(CodeEncoding::Utf8),
        code_bytes: None,
        code_hex: None,
        code_length: None,
        model_version: None,
        settings_version: None,
        recovery_request_id: None,
        duration_ms: Some(10),
        image_path: None,
        error_message: None,
    };
    let attempt = DecodeAttempt {
        event_id: 0,
        attempt_number: 1,
        transform: "original".into(),
        success: true,
        duration_ms: 2,
        error_message: None,
    };
    let mut first = make("FIRST");
    let mut second = make("SECOND");

    for event in [&mut first, &mut second] {
        r.record_processing(event, Some((&camera, "rtsp")), vec![attempt.clone()])
            .await
            .unwrap();
    }

    let mut replay = first.clone();
    r.record_processing(&mut replay, Some((&camera, "rtsp")), vec![attempt])
        .await
        .unwrap();

    assert_ne!(first.id, second.id);
    let events = r
        .list_events(&ScanFilter {
            camera_external_id: Some(camera),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(events.len(), 2);
    for expected in [first, second] {
        let saved = events.iter().find(|event| event.id == expected.id).unwrap();
        assert_eq!(saved.code, expected.code);
        assert!(saved.camera_id > 0);
        let attempts: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM decode_attempts WHERE event_id=$1 AND success",
        )
        .bind(saved.id)
        .fetch_one(r.pool_ref().unwrap())
        .await
        .unwrap();
        assert_eq!(attempts, 1);
    }
}

#[tokio::test]
async fn camera_upsert_and_deactivate() {
    let r = repo().await;

    let id = r
        .upsert_camera("upsert-cam", "gige", "GigE камера", "деталь-1")
        .await
        .unwrap();
    assert!(id > 0);

    // Повторный upsert не создаёт дубль.
    let id2 = r
        .upsert_camera("upsert-cam", "gige", "GigE камера v2", "деталь-1")
        .await
        .unwrap();
    assert_eq!(id, id2);

    // Деактивация вместо удаления.
    r.deactivate_camera("upsert-cam").await.unwrap();
    let cams = r.list_cameras().await.unwrap();
    let cam = cams.iter().find(|c| c.external_id == "upsert-cam").unwrap();
    assert!(!cam.active);
}

#[tokio::test]
async fn concurrent_model_registrations_reserve_distinct_versions() {
    let repository = repo().await;
    let (a, b) = tokio::join!(
        repository.register_model("checksum-a", "one.onnx", "1x3x160x160", "1x525x18"),
        repository.register_model("checksum-b", "two.onnx", "1x3x160x160", "1x525x18"),
    );
    let (a, b) = (a.unwrap(), b.unwrap());
    let versions = repository.list_model_versions().await.unwrap();
    let a = versions.iter().find(|row| row.id == a).unwrap();
    let b = versions.iter().find(|row| row.id == b).unwrap();
    assert_ne!(a.version, b.version);
    assert_eq!(a.file_path, "one.onnx");
    assert_eq!(b.file_path, "two.onnx");
}

#[tokio::test]
async fn model_version_two_step_publish() {
    let r = repo().await;

    // Шаг 1: регистрация (не опубликована).
    let id = r
        .register_model("abc123", "/models/v1.onnx", "1x3x256x256", "1x1x256x256")
        .await
        .unwrap();
    assert!(id > 0);

    let versions_before = r.list_model_versions().await.unwrap();
    let new_version = versions_before.iter().find(|v| v.id == id).unwrap();
    assert!(
        new_version.published_at.is_none(),
        "новая модель не опубликована"
    );

    // Шаг 2: публикация.
    r.publish_model(id, "testkey").await.unwrap();
    let versions_after = r.list_model_versions().await.unwrap();
    let published = versions_after.iter().find(|v| v.id == id).unwrap();
    assert!(published.published_at.is_some(), "модель опубликована");

    // Активная версия — опубликованная (последняя по времени публикации).
    let active = r.active_model_version().await.unwrap();
    assert!(active.is_some());

    // Повторная публикация той же модели не ломает состояние.
    r.publish_model(id, "testkey").await.unwrap();
    let versions_final = r.list_model_versions().await.unwrap();
    let still = versions_final.iter().find(|v| v.id == id).unwrap();
    assert!(still.published_at.is_some());
}

#[tokio::test]
async fn retrain_request_stored() {
    let r = repo().await;
    let cam_id = ensure_camera(&r).await;

    // Создаём событие для ссылки в запросе.
    let mut event = ScanEvent {
        id: None,
        camera_id: cam_id,
        camera_external_id: None,
        frame_index: 99,
        captured_at: 1700000002000,
        state: ScanEventState::Unreadable,
        corners: None,
        code: None,
        code_encoding: None,
        code_bytes: None,
        code_hex: None,
        code_length: None,
        model_version: None,
        settings_version: None,
        recovery_request_id: None,
        duration_ms: Some(5),
        image_path: None,
        error_message: None,
    };
    r.record_event(&mut event).await.unwrap();

    // Запрос на дообучение: не запускает обучение.
    let req_id = r
        .create_retrain_request(&[event.id.unwrap()], "testkey", "низкое качество")
        .await
        .unwrap();
    assert!(req_id > 0);

    let reqs = r.list_retrain_requests().await.unwrap();
    assert!(!reqs.is_empty());
}

#[tokio::test]
async fn stats_and_csv() {
    let r = repo().await;
    let cam_id = ensure_camera(&r).await;

    let mut event = ScanEvent {
        id: None,
        camera_id: cam_id,
        camera_external_id: None,
        frame_index: 200,
        captured_at: 1700000003000,
        state: ScanEventState::Blurred,
        corners: None,
        code: None,
        code_encoding: None,
        code_bytes: None,
        code_hex: None,
        code_length: None,
        model_version: None,
        settings_version: None,
        recovery_request_id: None,
        duration_ms: Some(3),
        image_path: None,
        error_message: None,
    };
    r.record_event(&mut event).await.unwrap();

    let stats = r.stats(0, 9999999999999).await.unwrap();
    assert!(!stats.is_empty());

    let csv = r.export_csv(0, 9999999999999).await.unwrap();
    assert!(csv.contains("blurred"));
}

#[tokio::test]
async fn disk_journal_fallback() {
    // Подключение к заведомо недоступной БД: сервис должен
    // работать через локальный журнал.
    let directory =
        std::env::temp_dir().join(format!("irec-journal-test-{}", uuid::Uuid::new_v4()));
    let r = Repository::connect("postgres://unused@127.0.0.1:1/unreachable", &directory).await;

    let mut event = ScanEvent {
        id: None,
        camera_id: 1,
        camera_external_id: None,
        frame_index: 1,
        captured_at: 1700000004000,
        state: ScanEventState::Error,
        corners: None,
        code: None,
        code_encoding: None,
        code_bytes: None,
        code_hex: None,
        code_length: None,
        model_version: None,
        settings_version: None,
        recovery_request_id: None,
        duration_ms: Some(1),
        image_path: None,
        error_message: Some("test".into()),
    };

    // Запись проходит через журнал, ошибки нет.
    r.record_event(&mut event).await.unwrap();
    assert!(event.id.is_some());
    let saved: ScanEvent = serde_json::from_str(
        std::fs::read_to_string(directory.join("journal.jsonl"))
            .unwrap()
            .trim(),
    )
    .unwrap();
    assert_eq!(saved.id, event.id);
    assert_eq!(saved.state, ScanEventState::Error);
    std::fs::remove_dir_all(directory).unwrap();
}
#[tokio::test]
async fn api_enforces_roles_camera_scope_and_persisted_versions() {
    use axum::{
        Router,
        body::{Body, to_bytes},
        http::{Method, Request, StatusCode},
    };
    use rdm_vision::{
        api::{AppState, Inner, Thresholds, build_router},
        auth::ApiKeyService,
    };
    use std::sync::{Arc, Mutex};
    use tower::ServiceExt;

    async fn call(
        app: &Router,
        method: Method,
        path: &str,
        key: Option<&str>,
        body: Body,
    ) -> axum::response::Response {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header("content-type", "application/json");
        let request = if let Some(key) = key {
            request.header("x-api-key", key)
        } else {
            request
        };
        app.clone()
            .oneshot(request.body(body).unwrap())
            .await
            .unwrap()
    }

    let repo = Arc::new(repo().await);
    let keys = Arc::new(ApiKeyService::new(repo.pool_ref().cloned()));
    let defaults = Thresholds {
        confidence: 0.4,
        sharpness: 15.0,
        version: 1,
    };
    let thresholds = repo.load_thresholds(defaults).await.unwrap();
    let app = build_router(Arc::new(AppState {
        inner: Arc::new(Inner {
            repository: Some(repo.clone()),
            keys: keys.clone(),
            thresholds: Arc::new(Mutex::new(thresholds)),
            models: None,
            cameras: Arc::new(rdm_vision::sources::CameraControl::default()),
            backup: None,
            metrics: Arc::new(rdm_vision::pipeline::Stats::default()),
            training_root: std::path::PathBuf::from("/tmp/irec-training-test"),
            inspector: None,
        }),
    }));

    assert_eq!(
        call(&app, Method::GET, "/health", None, Body::empty())
            .await
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        call(&app, Method::GET, "/api/events", None, Body::empty())
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );

    let openapi = call(&app, Method::GET, "/openapi.json", None, Body::empty()).await;
    assert_eq!(openapi.status(), StatusCode::OK);
    let openapi: serde_json::Value =
        serde_json::from_slice(&to_bytes(openapi.into_body(), 100_000).await.unwrap()).unwrap();
    for (path, operations) in openapi["paths"].as_object().unwrap() {
        if !path.starts_with("/api/") {
            continue;
        }
        let path = path.replace("{id}", "1");
        for method in operations.as_object().unwrap().keys() {
            let method = Method::from_bytes(method.to_uppercase().as_bytes()).unwrap();
            let response = call(&app, method.clone(), &path, None, Body::empty()).await;
            assert_eq!(
                response.status(),
                StatusCode::UNAUTHORIZED,
                "{method} {path}"
            );
        }
    }

    async fn assert_error(response: axum::response::Response, status: StatusCode, code: &str) {
        assert_eq!(response.status(), status);
        let header = response.headers()["x-request-id"]
            .to_str()
            .unwrap()
            .to_owned();
        let body: serde_json::Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 8192).await.unwrap()).unwrap();
        assert_eq!(body["error"]["code"], code);
        assert_eq!(body["error"]["request_id"], header);
        assert!(uuid::Uuid::parse_str(&header).is_ok());
    }

    let own = format!("scope-{}", uuid::Uuid::new_v4());
    repo.upsert_camera(&own, "rtsp", &own, "").await.unwrap();
    let operator = keys
        .create_scoped("operator", "test", None, Some(std::slice::from_ref(&own)))
        .await
        .unwrap();
    assert_eq!(
        call(
            &app,
            Method::GET,
            "/api/stats",
            Some(&operator.value),
            Body::empty()
        )
        .await
        .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(
            &app,
            Method::GET,
            "/api/events?camera=another",
            Some(&operator.value),
            Body::empty()
        )
        .await
        .status(),
        StatusCode::FORBIDDEN
    );
    let response = call(
        &app,
        Method::GET,
        "/api/cameras",
        Some(&operator.value),
        Body::empty(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let response: serde_json::Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 8192).await.unwrap()).unwrap();
    assert_eq!(response["cameras"].as_array().unwrap().len(), 1);
    assert_eq!(response["cameras"][0]["external_id"], own);

    let engineer = keys.create("engineer", "test", None).await.unwrap();
    assert_error(
        call(
            &app,
            Method::GET,
            "/api/events?limit=invalid",
            Some(&engineer.value),
            Body::empty(),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "INVALID_PARAM",
    )
    .await;
    assert_error(
        call(
            &app,
            Method::GET,
            "/api/events/invalid/image",
            Some(&engineer.value),
            Body::empty(),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "INVALID_PARAM",
    )
    .await;
    assert_error(
        call(
            &app,
            Method::PUT,
            "/api/thresholds",
            Some(&engineer.value),
            Body::from("{"),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "INVALID_PARAM",
    )
    .await;
    let unchanged = repo.load_thresholds(defaults).await.unwrap();
    assert_eq!(unchanged.version, thresholds.version);
    assert_eq!(unchanged.confidence, thresholds.confidence);

    let threshold_body = || {
        Body::from(
            serde_json::json!({
                "confidence": 0.65, "sharpness": 25.0, "version": thresholds.version
            })
            .to_string(),
        )
    };
    let response = call(
        &app,
        Method::PUT,
        "/api/thresholds",
        Some(&engineer.value),
        threshold_body(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let response = call(
        &app,
        Method::PUT,
        "/api/thresholds",
        Some(&engineer.value),
        threshold_body(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let stored = repo.load_thresholds(defaults).await.unwrap();
    assert_eq!(stored.version, thresholds.version + 1);
    assert!((stored.confidence - 0.65).abs() < f32::EPSILON);
    assert_eq!(stored.sharpness, 25.0);
    let attempt = |confidence: f32| {
        Body::from(
            serde_json::json!({
                "confidence": confidence, "sharpness": 30.0, "version": stored.version
            })
            .to_string(),
        )
    };
    let (a, b) = tokio::join!(
        call(
            &app,
            Method::PUT,
            "/api/thresholds",
            Some(&engineer.value),
            attempt(0.7)
        ),
        call(
            &app,
            Method::PUT,
            "/api/thresholds",
            Some(&engineer.value),
            attempt(0.8)
        ),
    );
    let (success, conflict, expected) = if a.status() == StatusCode::OK {
        (a, b, 0.7)
    } else {
        (b, a, 0.8)
    };
    assert_eq!(success.status(), StatusCode::OK);
    assert_error(conflict, StatusCode::CONFLICT, "VERSION_CONFLICT").await;
    let persisted = repo.load_thresholds(defaults).await.unwrap();
    assert_eq!(persisted.version, stored.version + 1);
    assert_eq!(persisted.confidence, expected);

    assert_eq!(
        call(
            &app,
            Method::GET,
            "/api/keys",
            Some(&engineer.value),
            Body::empty()
        )
        .await
        .status(),
        StatusCode::FORBIDDEN
    );

    let id: i64 = sqlx::query_scalar("SELECT id FROM api_keys WHERE key_prefix=$1")
        .bind(operator.prefix)
        .fetch_one(repo.pool_ref().unwrap())
        .await
        .unwrap();
    keys.revoke(id).await.unwrap();
    assert_eq!(
        call(
            &app,
            Method::GET,
            "/api/events",
            Some(&operator.value),
            Body::empty()
        )
        .await
        .status(),
        StatusCode::UNAUTHORIZED
    );
    let pool = repo.pool_ref().unwrap();
    pool.close().await;
    assert_error(
        call(
            &app,
            Method::GET,
            "/api/session",
            Some(&engineer.value),
            Body::empty(),
        )
        .await,
        StatusCode::SERVICE_UNAVAILABLE,
        "AUTH_UNAVAILABLE",
    )
    .await;
}

#[tokio::test]
async fn revision_follows_commits_and_updates_in_place() {
    let repository = repo().await;
    let pool = repository.pool_ref().unwrap();
    let camera = format!("cursor-{}", uuid::Uuid::new_v4());
    let camera_id = repository
        .upsert_camera(&camera, "rtsp", &camera, "")
        .await
        .unwrap();
    let filter = ScanFilter {
        camera_external_id: Some(camera.clone()),
        limit: Some(1),
        ..Default::default()
    };
    let (_, start) = repository.event_page(&filter, None, None).await.unwrap();
    let (missing, restored) = repository
        .event_page(&filter, None, Some(i64::MAX))
        .await
        .unwrap();
    assert!(missing.is_empty());
    assert!((start..i64::MAX).contains(&restored));
    let mut earlier = pool.begin().await.unwrap();
    sqlx::query("SELECT now()")
        .execute(&mut *earlier)
        .await
        .unwrap();
    let insert = "INSERT INTO scan_events (id,camera_id,frame_index,captured_at,state)
                  VALUES ($1,$2,42,now(),'recovery_pending')";
    let late_id = Repository::allocate_event_id();
    let first_id = Repository::allocate_event_id();
    sqlx::query(insert)
        .bind(first_id)
        .bind(camera_id)
        .execute(pool)
        .await
        .unwrap();
    let (first, cursor) = repository
        .event_page(&filter, None, Some(start))
        .await
        .unwrap();
    assert_eq!(first[0].id, Some(first_id));
    sqlx::query(insert)
        .bind(late_id)
        .bind(camera_id)
        .execute(&mut *earlier)
        .await
        .unwrap();
    earlier.commit().await.unwrap();
    sqlx::query("UPDATE scan_events SET state='decoded_after_recovery' WHERE id=$1")
        .bind(first_id)
        .execute(pool)
        .await
        .unwrap();
    let (second, next) = repository
        .event_page(&filter, None, Some(cursor))
        .await
        .unwrap();
    assert_eq!(second[0].id, Some(late_id));
    let (updated, end) = repository
        .event_page(&filter, None, Some(next))
        .await
        .unwrap();
    assert_eq!(updated[0].id, Some(first_id));
    assert_eq!(updated[0].state, ScanEventState::DecodedAfterRecovery);
    assert!(end > next && next > cursor);
    for (scope, anchor) in [(None, end), (Some(&[][..]), start)] {
        let (empty, unchanged) = repository
            .event_page(&filter, scope, Some(anchor))
            .await
            .unwrap();
        assert!(empty.is_empty());
        assert_eq!(unchanged, anchor);
    }
}
