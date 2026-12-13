use std::sync::Arc;
use std::time::{Duration, SystemTime};

use axum::http::StatusCode;
use rdm_vision::data::{Frame, PixelFormat};
use rdm_vision::repository::{CodeEncoding, Repository, ScanEvent, ScanEventState};
use serde_json::{Value, json};
use uuid::Uuid;

use super::fixture::Fixture;

#[tokio::test]
async fn camera_keys_journal_statistics_and_retrain_use_real_router() {
    let f = Fixture::new(None).await;
    assert_eq!(f.get("/api/session", &f.admin).await["role"], "admin");
    assert_eq!(f.get("/api/metrics", &f.admin).await["processed_frames"], 0);
    let camera = format!("fixture-{}", Uuid::new_v4());
    let camera_path = format!("/api/cameras/{camera}");
    let created = f
        .post(
            "/api/cameras",
            &f.admin,
            json!({
                "external_id": camera, "kind": "rtsp", "part_type": "fixture",
            }),
            StatusCode::CREATED,
        )
        .await;
    let camera_id = created["id"].as_i64().unwrap();
    f.cameras.add_source(&camera, Duration::from_secs(60), None);
    let frame = Arc::new(Frame {
        camera_id: camera.clone(),
        captured_at: SystemTime::now(),
        width: 8,
        height: 8,
        format: PixelFormat::Gray8,
        data: vec![128; 64],
    });
    assert!(f.cameras.observe(frame.clone(), false).is_none());
    let monitor = format!("{camera_path}/monitor");
    let preview = f.get(&monitor, &f.admin).await;
    assert_eq!(preview["available"], true);
    assert_eq!(preview["width"], 8);
    assert!(preview["image"].as_str().unwrap().starts_with("/9j/"));
    f.call(
        "GET",
        &monitor,
        &f.engineer,
        Value::Null,
        StatusCode::FORBIDDEN,
    )
    .await;
    let calibration = format!("{camera_path}/calibration");
    assert_eq!(f.get(&calibration, &f.admin).await["frame"]["width"], 8);
    assert!(
        f.call(
            "GET",
            &format!("{calibration}/frame"),
            &f.admin,
            Value::Null,
            StatusCode::OK
        )
        .await
        .starts_with(b"\x89PNG")
    );
    f.post(
        &calibration,
        &f.admin,
        json!({
            "zone": [0,0,8,8],"exposure_confirmed":true,"position_confirmed":true
        }),
        StatusCode::NO_CONTENT,
    )
    .await;
    assert!(f.cameras.observe(frame.clone(), false).is_some());
    let threshold = format!("{camera_path}/thresholds");
    let version = f.get(&threshold, &f.engineer).await["thresholds"]["version"]
        .as_i64()
        .unwrap();
    f.call(
        "PUT",
        &threshold,
        &f.engineer,
        json!({
            "confidence":0.55,"sharpness":10,"version":version
        }),
        StatusCode::OK,
    )
    .await;
    assert_eq!(
        f.get(&threshold, &f.engineer).await["thresholds"]["version"],
        version + 1
    );

    let issued = f
        .post(
            "/api/keys",
            &f.admin,
            json!({
                "role":"operator","owner_label":"camera operator","cameras":[camera]
            }),
            StatusCode::CREATED,
        )
        .await;
    let key_id = f.get("/api/keys", &f.admin).await["keys"]
        .as_array()
        .unwrap()
        .iter()
        .find(|key| key["prefix"] == issued["prefix"])
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    let key_path = format!("/api/keys/{key_id}");
    let scoped = issued["key"].as_str().unwrap();
    assert_eq!(f.get("/api/session", scoped).await["all_cameras"], false);
    f.call(
        "PUT",
        &key_path,
        &f.admin,
        json!({"expires_at":4102444800000_i64}),
        StatusCode::NO_CONTENT,
    )
    .await;

    let keys = f.get("/api/keys", &f.admin).await;
    let renewed = keys["keys"]
        .as_array()
        .unwrap()
        .iter()
        .find(|key| key["id"] == key_id)
        .unwrap();
    assert_eq!(renewed["expires_at"], 4102444800000_i64);
    assert!(renewed.get("key").is_none());

    let mut event = ScanEvent {
        id: Some(Repository::allocate_event_id()),
        camera_id,
        camera_external_id: Some(camera.clone()),
        frame_index: 1,
        captured_at: 1700000000000,
        state: ScanEventState::Decoded,
        corners: None,
        code: Some("ARCH-FIXTURE".into()),
        code_encoding: Some(CodeEncoding::Utf8),
        code_bytes: None,
        code_hex: None,
        code_length: None,
        model_version: None,
        settings_version: None,
        recovery_request_id: None,
        duration_ms: Some(1),
        image_path: None,
        error_message: None,
    };
    let event_id = event.id.unwrap();
    let diagnostic = f
        .repo
        .diagnostics()
        .write(event_id, &frame)
        .unwrap()
        .unwrap();
    event.image_path = Some(diagnostic.path.clone());
    f.repo
        .record_processing_with_diagnostic(&mut event, None, Vec::new(), Some(diagnostic))
        .await
        .unwrap();
    let list = f.get(&format!("/api/events?camera={camera}"), scoped).await;
    assert_eq!(list["events"][0]["id"], event_id);
    assert!(
        f.call(
            "GET",
            &format!("/api/events/{event_id}/image"),
            scoped,
            Value::Null,
            StatusCode::OK
        )
        .await
        .starts_with(b"\x89PNG")
    );
    let stats = f
        .get(
            "/api/stats?from=1699999999999&to=1700000000001",
            &f.engineer,
        )
        .await;
    assert!(
        stats["rows"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["camera_external_id"] == camera && row["count"] == 1)
    );
    let report = f
        .call(
            "GET",
            "/api/report/export?from=1699999999999&to=1700000000001",
            &f.engineer,
            Value::Null,
            StatusCode::OK,
        )
        .await;
    assert!(String::from_utf8(report).unwrap().contains(&camera));
    let request = f
        .post(
            "/api/retrain",
            &f.engineer,
            json!({"event_ids":[event_id]}),
            StatusCode::CREATED,
        )
        .await;
    assert!(
        f.get("/api/retrain", &f.engineer).await["requests"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["id"] == request["id"])
    );
    f.call(
        "DELETE",
        &camera_path,
        &f.admin,
        Value::Null,
        StatusCode::NO_CONTENT,
    )
    .await;
    assert!(f.cameras.observe(frame, false).is_none());
    let changes: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM settings_audit WHERE object='camera' AND object_id=$1 AND key_prefix IS NOT NULL")
        .bind(camera_id).fetch_one(f.repo.pool_ref().unwrap()).await.unwrap();
    assert_eq!(changes, 2);
    f.call(
        "DELETE",
        &key_path,
        &f.admin,
        Value::Null,
        StatusCode::NO_CONTENT,
    )
    .await;
    f.call(
        "GET",
        "/api/session",
        scoped,
        Value::Null,
        StatusCode::UNAUTHORIZED,
    )
    .await;
}

#[tokio::test]
async fn camera_source_is_persistent_and_rejects_embedded_credentials() {
    let f = Fixture::new(None).await;
    let camera = format!("source-{}", Uuid::new_v4());
    let body = |address: &str| json!({"external_id": camera, "kind": "rtsp", "address": address});
    for invalid in [
        "rtsp://user:pass@localhost/live",
        "rtsp://localhost/live?token=abc",
        "file:///tmp/test",
    ] {
        f.post(
            "/api/cameras",
            &f.admin,
            body(invalid),
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await;
    }
    let url = "rtsp://localhost:8554/live";
    f.post("/api/cameras", &f.admin, body(url), StatusCode::CREATED)
        .await;
    f.post("/api/cameras", &f.admin, body(url), StatusCode::CONFLICT)
        .await;
    let sources = f.repo.source_addresses().await.unwrap();
    assert!(
        sources
            .iter()
            .any(|row| row.id == camera && row.kind == "rtsp" && row.address == url)
    );
    let listed = f.get("/api/cameras", &f.admin).await.to_string();
    assert!(!listed.contains("user:pass"));
    assert!(!listed.contains("token=abc"));
    assert!(listed.contains("rtsp://localhost:8554/live"));
    f.call(
        "DELETE",
        &format!("/api/cameras/{camera}"),
        &f.admin,
        Value::Null,
        StatusCode::NO_CONTENT,
    )
    .await;
    assert!(
        !f.repo
            .source_addresses()
            .await
            .unwrap()
            .iter()
            .any(|row| row.id == camera)
    );
}

#[tokio::test]
async fn startup_reconciliation_preserves_unknown_files_and_fails_closed() {
    let f = Fixture::new(None).await;
    let images = f.data.join("diagnostics");
    std::fs::create_dir_all(&images).unwrap();
    let orphan = images.join("-4242.png");
    let other = images.join("notes.txt");
    std::fs::write(&orphan, b"unreferenced").unwrap();
    std::fs::write(&other, b"keep").unwrap();
    let journal = f.data.join("journal.jsonl");
    std::fs::write(&journal, b"corrupt\n").unwrap();
    assert!(f.repo.reconcile_diagnostics_on_startup().await.is_err());
    assert!(orphan.exists());
    std::fs::remove_file(&journal).unwrap();
    f.repo.reconcile_diagnostics_on_startup().await.unwrap();
    assert!(!orphan.exists());
    assert!(other.exists());
    let saved = std::fs::read_dir(f.data.join("diagnostics-unlinked"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap();
    assert_eq!(std::fs::read(saved.path()).unwrap(), b"unreferenced");
}

#[tokio::test]
async fn usb_source_is_admin_only_and_persists_capture_options() {
    let f = Fixture::new(None).await;
    let camera = format!("usb-{}", Uuid::new_v4());
    let path = "/api/cameras";
    assert!(f.get(path, &f.admin).await["usb_devices"].is_array());
    assert!(f.get("/api/cameras?usb_modes=true", &f.admin).await["usb_modes"].is_object());
    assert!(f.get(path, &f.engineer).await.get("usb_devices").is_none());
    let address = "/dev/video2?size=640x480&fps=30";
    let body = |address: &str| json!({"external_id": camera, "kind":"usb","address":address});
    f.post(path, &f.engineer, body(address), StatusCode::FORBIDDEN)
        .await;
    f.post(
        path,
        &f.admin,
        body("/etc/passwd"),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
    f.post(path, &f.admin, body(address), StatusCode::CREATED)
        .await;
    assert!(
        f.repo
            .source_addresses()
            .await
            .unwrap()
            .iter()
            .any(|row| { row.id == camera && row.kind == "usb" && row.address == address })
    );
}

#[tokio::test]
async fn patch_camera_rejects_stale_revision_and_keeps_usb_geometry() {
    let f = Fixture::new(None).await;
    let camera = format!("live-{}", Uuid::new_v4());
    f.post(
        "/api/cameras",
        &f.admin,
        json!({
            "external_id": camera,
            "kind": "usb",
            "address": "/dev/video2?size=640x480&fps=15"
        }),
        StatusCode::CREATED,
    )
    .await;
    let listed = f.get("/api/cameras", &f.admin).await;
    let row = listed["cameras"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["external_id"] == camera)
        .cloned()
        .unwrap();
    let revision = row["revision"].as_i64().unwrap();
    f.call(
        "PATCH",
        &format!("/api/cameras/{camera}"),
        &f.engineer,
        json!({"expected_revision": revision, "process_fps": 4.0}),
        StatusCode::FORBIDDEN,
    )
    .await;
    f.call(
        "PATCH",
        &format!("/api/cameras/{camera}"),
        &f.admin,
        json!({"expected_revision": revision + 9, "process_fps": 4.0}),
        StatusCode::CONFLICT,
    )
    .await;
    let updated = serde_json::from_slice::<Value>(
        &f.call(
            "PATCH",
            &format!("/api/cameras/{camera}"),
            &f.admin,
            json!({"expected_revision": revision, "process_fps": 4.0, "stream_fps": 20.0}),
            StatusCode::OK,
        )
        .await,
    )
    .unwrap();
    assert_eq!(updated["calibration_reset"], false);
    assert_eq!(updated["revision"], revision + 1);
    let source = f
        .repo
        .source_addresses()
        .await
        .unwrap()
        .into_iter()
        .find(|row| row.id == camera)
        .unwrap();
    assert!(source.address.contains("size=640x480"));
    assert!(source.address.contains("fps=20"));
}
