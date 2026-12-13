use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use rdm_vision::api::{AppState, Inner, Thresholds, build_router};
use rdm_vision::auth::ApiKeyService;
use rdm_vision::backup::BackupService;
use rdm_vision::detector::ModelRuntime;
use rdm_vision::pipeline::Stats;
use rdm_vision::repository::Repository;
use rdm_vision::sources::CameraControl;
use serde_json::Value;
use tower::ServiceExt;
use uuid::Uuid;

pub(super) struct Fixture {
    router: Router,
    pub(super) repo: Arc<Repository>,
    pub(super) cameras: Arc<CameraControl>,
    pub(super) admin: String,
    pub(super) engineer: String,
    pub(super) url: String,
    pub(super) data: PathBuf,
}

impl Fixture {
    pub(super) async fn new(models: Option<Arc<ModelRuntime>>) -> Self {
        let url = std::env::var("TEST_DATABASE_URL").expect("isolated PostgreSQL URL");
        let data = std::env::temp_dir().join(format!("irec-api-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&data).unwrap();
        let config = data.join("config.json");
        std::fs::write(&config, br#"{"cameras":[]}"#).unwrap();
        let repo = Arc::new(Repository::connect(&url, &data).await);
        let pool = repo.pool_ref().unwrap().clone();
        let keys = Arc::new(ApiKeyService::new(Some(pool.clone())));
        let admin = keys
            .create("admin", "api fixture", None)
            .await
            .unwrap()
            .value;
        let engineer = keys
            .create("engineer", "api fixture", None)
            .await
            .unwrap()
            .value;
        let thresholds = repo
            .load_thresholds(Thresholds {
                version: 1,
                confidence: 0.35,
                sharpness: 15.0,
            })
            .await
            .unwrap();
        let cameras = Arc::new(CameraControl::default());
        let backup = Arc::new(BackupService::new(pool, url.clone(), config, data.clone()));
        let router = build_router(Arc::new(AppState {
            inner: Arc::new(Inner {
                repository: Some(repo.clone()),
                keys,
                thresholds: Arc::new(Mutex::new(thresholds)),
                models,
                cameras: cameras.clone(),
                backup: Some(backup),
                metrics: Arc::new(Stats::default()),
                training_root: data.join("training"),
                inspector: None,
            }),
        }));
        Self {
            router,
            repo,
            cameras,
            admin,
            engineer,
            url,
            data,
        }
    }

    pub(super) async fn call(
        &self,
        method: &str,
        path: &str,
        key: &str,
        body: Value,
        status: StatusCode,
    ) -> Vec<u8> {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header("x-api-key", key)
            .header("content-type", "application/json")
            .body(if body.is_null() {
                Body::empty()
            } else {
                Body::from(body.to_string())
            })
            .unwrap();
        let response = self.router.clone().oneshot(request).await.unwrap();
        let actual = response.status();
        let body = to_bytes(response.into_body(), 2_000_000)
            .await
            .unwrap()
            .to_vec();
        assert_eq!(
            actual,
            status,
            "{method} {path}: {}",
            String::from_utf8_lossy(&body)
        );
        body
    }

    pub(super) async fn get(&self, path: &str, key: &str) -> Value {
        serde_json::from_slice(
            &self
                .call("GET", path, key, Value::Null, StatusCode::OK)
                .await,
        )
        .unwrap()
    }

    pub(super) async fn post(
        &self,
        path: &str,
        key: &str,
        request: Value,
        status: StatusCode,
    ) -> Value {
        let result = self.call("POST", path, key, request, status).await;
        if result.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&result).unwrap()
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.data);
    }
}
