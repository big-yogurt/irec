use std::sync::Arc;

use crate::api::input::ApiPath;
use crate::api::request_context::RequestId;
use crate::api::response::{check_role, error_response, forbidden, internal_error};
use crate::api::state::{AppState, AuthRole};
use crate::auth::Operation;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde_json::json;
use sha2::{Digest, Sha256};

pub(in crate::api::router) async fn publish_job(
    State(state): State<Arc<AppState>>,
    Extension(role): Extension<AuthRole>,
    Extension(request_id): Extension<RequestId>,
    ApiPath(id): ApiPath<i64>,
) -> Response {
    let request_id = request_id.into_string();
    if check_role(&role, Operation::ManageTraining).is_none() || role.0.cameras.is_some() {
        return forbidden(&request_id);
    }
    let Some(repo) = &state.inner.repository else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "DB_UNAVAILABLE",
            "база данных недоступна",
            &request_id,
        );
    };
    let Ok(Some(job)) = repo.training_job(id).await else {
        return error_response(
            StatusCode::NOT_FOUND,
            "NOT_FOUND",
            "задание не найдено",
            &request_id,
        );
    };
    if job.state != "ready" {
        return error_response(
            StatusCode::CONFLICT,
            "JOB_CLOSED",
            "публикуется только готовый артефакт",
            &request_id,
        );
    }
    let Some(rel) = job.artifact_rel.as_deref() else {
        return error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "INVALID_PARAM",
            "нет файла модели",
            &request_id,
        );
    };
    let path = state.inner.training_root.join(rel);
    let root = state.inner.training_root.clone();
    let bytes = match tokio::fs::read(&path).await {
        Ok(bytes) if bytes.len() > 16 && bytes.windows(4).any(|chunk| chunk == b"onnx") => bytes,
        _ => {
            return error_response(
                StatusCode::UNPROCESSABLE_ENTITY,
                "INVALID_PARAM",
                "файл не похож на ONNX",
                &request_id,
            );
        }
    };
    if path
        .canonicalize()
        .ok()
        .is_none_or(|full| !full.starts_with(&root))
    {
        return forbidden(&request_id);
    }
    let digest = bytes.iter().fold(Sha256::new(), |mut hasher, byte| {
        hasher.update([*byte]);
        hasher
    });
    let sha = digest
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    if job.onnx_sha256.as_deref() != Some(sha.as_str()) {
        return error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "INVALID_PARAM",
            "контрольная сумма не совпала",
            &request_id,
        );
    }
    if job.target == "recovery" {
        let candidate = root.join("recovery-candidates").join(format!("{id}.onnx"));
        if let Some(parent) = candidate.parent() {
            let _ = tokio::fs::create_dir_all(parent).await;
        }
        if tokio::fs::copy(&path, &candidate).await.is_err() {
            return internal_error("кандидат восстановления не записан", &request_id, "copy");
        }
        return Json(json!({
            "registered": false,
            "target": "recovery",
            "candidate": format!("recovery-candidates/{id}.onnx"),
            "sha256": sha,
            "note": "Рабочая модель восстановления не заменена. Подключение кандидата — отдельное действие."
        }))
        .into_response();
    }
    let shape = job
        .params
        .get("imgsz")
        .and_then(|v| v.as_i64())
        .unwrap_or(64)
        .to_string();
    match repo
        .register_model(&sha, &path.display().to_string(), &format!("1x1x{shape}x{shape}"), "pose")
        .await
    {
        Ok(model_id) => Json(json!({
            "registered": true,
            "model_id": model_id,
            "published": false,
            "sha256": sha,
            "note": "Модель добавлена в реестр и не активирована. Публикация остаётся отдельным подтверждением."
        }))
        .into_response(),
        Err(error) => internal_error("модель не зарегистрирована", &request_id, &error),
    }
}
