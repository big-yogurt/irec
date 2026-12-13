use crate::api::input::ApiJson;
use crate::api::request_context::RequestId;
use crate::api::response::{check_role, error_response, forbidden, internal_error};
use crate::api::state::{AppState, AuthRole};
use crate::auth::Operation;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

#[derive(Deserialize)]
pub(in crate::api::router) struct JobCreate {
    dataset_id: String,
    target: String,
    mode: String,
    epochs: i32,
    #[serde(default = "default_batch")]
    batch: i32,
    #[serde(default = "default_imgsz")]
    imgsz: i32,
    #[serde(default = "default_device")]
    device: String,
    #[serde(default = "default_seed")]
    seed: i32,
    retrain_request_id: Option<i64>,
    from_job_id: Option<i64>,
}

fn default_batch() -> i32 {
    2
}
fn default_imgsz() -> i32 {
    64
}
fn default_device() -> String {
    "cpu".into()
}
fn default_seed() -> i32 {
    1
}

pub(in crate::api::router) async fn create_job(
    State(state): State<Arc<AppState>>,
    Extension(role): Extension<AuthRole>,
    Extension(request_id): Extension<RequestId>,
    ApiJson(body): ApiJson<JobCreate>,
) -> Response {
    let request_id = request_id.into_string();
    if check_role(&role, Operation::ManageTraining).is_none() || role.0.cameras.is_some() {
        return forbidden(&request_id);
    }
    if !matches!(body.target.as_str(), "detector" | "recovery")
        || !matches!(body.mode.as_str(), "scratch" | "finetune")
        || !(1..=30).contains(&body.epochs)
        || !(1..=8).contains(&body.batch)
        || !matches!(body.imgsz, 32 | 64 | 128 | 256)
        || body.device != "cpu"
        || body.dataset_id.len() > 64
    {
        return error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "INVALID_PARAM",
            "проверьте режим, эпохи, batch, размер и устройство cpu",
            &request_id,
        );
    }
    let Some(repo) = &state.inner.repository else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "DB_UNAVAILABLE",
            "база данных недоступна",
            &request_id,
        );
    };
    let Some((target, _, _)) = repo.dataset_root(&body.dataset_id).await.unwrap_or(None) else {
        return error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "INVALID_PARAM",
            "набор не найден",
            &request_id,
        );
    };
    if target != body.target {
        return error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "INVALID_PARAM",
            "набор относится к другой модели",
            &request_id,
        );
    }
    if let Some(request) = body.retrain_request_id
        && repo.retrain_owner(request).await.unwrap_or(None).is_none()
    {
        return error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "INVALID_PARAM",
            "заявка не найдена",
            &request_id,
        );
    }
    if repo
        .active_training(role.0.key_id, &body.dataset_id, &body.target, &body.mode)
        .await
        .unwrap_or(None)
        .is_some()
    {
        return error_response(
            StatusCode::CONFLICT,
            "JOB_ACTIVE",
            "такое задание уже выполняется",
            &request_id,
        );
    }
    let mut params = json!({
        "batch": body.batch,
        "imgsz": body.imgsz,
        "device": body.device,
        "seed": body.seed,
        "note": if body.mode == "finetune" {
            "Дообучение продолжает выбранный готовый checkpoint на сервере. Смена ONNX без цикла обучения не считается дообучением."
        } else {
            "Обучение с нуля. ONNX появится только после экспортного шага."
        }
    });
    if body.mode == "finetune" {
        let source = match body.from_job_id {
            Some(id) => repo.training_job(id).await.ok().flatten(),
            None => repo.latest_ready_job(&body.target).await.ok().flatten(),
        };
        let Some(source) = source.filter(|job| job.state == "ready" && job.target == body.target)
        else {
            return error_response(
                StatusCode::UNPROCESSABLE_ENTITY,
                "INVALID_PARAM",
                "нет готового checkpoint для дообучения",
                &request_id,
            );
        };
        let Some(weights) = checkpoint(&state.inner.training_root, source.id, &source.target)
        else {
            return error_response(
                StatusCode::UNPROCESSABLE_ENTITY,
                "INVALID_PARAM",
                "checkpoint не найден на диске",
                &request_id,
            );
        };
        params["weights"] = json!(weights);
        params["from_job_id"] = json!(source.id);
    }
    match repo
        .insert_job(
            role.0.key_id,
            body.retrain_request_id,
            &body.target,
            &body.mode,
            &body.dataset_id,
            &params,
            body.epochs,
        )
        .await
    {
        Ok(id) => (
            StatusCode::ACCEPTED,
            Json(json!({"id": id, "state": "queued"})),
        )
            .into_response(),
        Err(error) => internal_error("задание не поставлено в очередь", &request_id, &error),
    }
}

fn checkpoint(root: &std::path::Path, id: i64, target: &str) -> Option<String> {
    if target == "detector" {
        let rel = format!("jobs/{id}/run/weights/best.pt");
        return root.join(&rel).is_file().then_some(rel);
    }
    let dir = root.join(format!("jobs/{id}/nn"));
    let mut entries = std::fs::read_dir(&dir)
        .ok()?
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.path().is_dir())
        .collect::<Vec<_>>();
    entries.sort_by_key(|entry| entry.file_name());
    let name = entries.last()?.file_name();
    Some(format!("jobs/{id}/nn/{}", name.to_string_lossy()))
}
