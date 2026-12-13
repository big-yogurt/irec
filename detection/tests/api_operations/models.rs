use std::path::PathBuf;
use std::sync::Arc;

use axum::http::StatusCode;
use rdm_vision::detector::ModelRuntime;
use serde_json::json;
use sha2::{Digest, Sha256};

use super::fixture::Fixture;

#[tokio::test]
#[ignore = "requires the trained ONNX artifact"]
async fn publish_trained_model() {
    let model_dir =
        PathBuf::from(std::env::var_os("TEST_MODEL_DIR").expect("trained demo model directory"));
    let model = model_dir.join("best.onnx");
    let checksum: String = Sha256::digest(std::fs::read(&model).unwrap())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let mut profile = rdm_vision::config::DetectConfig {
        model_path: model.to_string_lossy().into(),
        input_size: 160,
        confidence_threshold: 0.30,
        bootstrap_sha256: Some(checksum.clone()),
        ..Default::default()
    };
    assert_eq!(
        ModelRuntime::new(profile.clone()).unwrap().version(),
        Some(0)
    );
    let trusted = profile.clone();
    profile.bootstrap_sha256 = Some("0".repeat(64));
    assert!(ModelRuntime::new(profile.clone()).is_err());
    let broken_local = profile.clone();
    profile.bootstrap_sha256 = None;
    assert!(ModelRuntime::new(profile).unwrap().version().is_none());
    let runtime = Arc::new(
        ModelRuntime::new(rdm_vision::config::DetectConfig {
            model_path: model.to_string_lossy().into(),
            input_size: 160,
            ..Default::default()
        })
        .unwrap(),
    );
    let f = Fixture::new(Some(runtime)).await;
    let registered = f.post("/api/models", &f.admin, json!({
        "checksum":checksum,"file_path":"best.onnx","input_shape":"1x3x160x160","output_shape":"1x525x18",
    }), StatusCode::CREATED).await;
    f.post(
        &format!("/api/models/{}/publish", registered["id"]),
        &f.admin,
        json!({"control_image":"control.png"}),
        StatusCode::NO_CONTENT,
    )
    .await;
    assert!(
        f.get("/api/models", &f.admin).await["models"]
            .as_array()
            .unwrap()
            .iter()
            .any(|model| model["id"] == registered["id"] && !model["published_at"].is_null())
    );

    let published = f.repo.active_model_version().await.unwrap().unwrap();
    let restarted = ModelRuntime::start(broken_local, &f.repo).await.unwrap();
    assert_eq!(restarted.version(), Some(published));

    let offline = rdm_vision::repository::Repository::connect(&f.url, f.data.join("offline")).await;
    offline.pool_ref().unwrap().close().await;
    let fallback = ModelRuntime::start(trusted, &offline).await.unwrap();
    assert_eq!(fallback.version(), Some(0));
    assert!(fallback.retry_publication(&offline).await.is_err());
    assert_eq!(fallback.version(), Some(0));
    fallback.retry_publication(&f.repo).await.unwrap();
    assert_eq!(fallback.version(), Some(published));
    fallback.retry_publication(&offline).await.unwrap();
    assert_eq!(fallback.version(), Some(published));
}
