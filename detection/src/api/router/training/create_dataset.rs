use crate::api::input::ApiJson;
use crate::api::request_context::RequestId;
use crate::api::response::{check_role, error_response, forbidden, internal_error};
use crate::api::state::{AppState, AuthRole};
use crate::auth::Operation;
use crate::training::synthetic;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

#[derive(Deserialize)]
pub(in crate::api::router) struct DatasetCreate {
    target: String,
    label: String,
}

pub(in crate::api::router) async fn create_dataset(
    State(state): State<Arc<AppState>>,
    Extension(role): Extension<AuthRole>,
    Extension(request_id): Extension<RequestId>,
    ApiJson(body): ApiJson<DatasetCreate>,
) -> Response {
    let request_id = request_id.into_string();
    if check_role(&role, Operation::ManageTraining).is_none() || role.0.cameras.is_some() {
        return forbidden(&request_id);
    }
    if !matches!(body.target.as_str(), "detector" | "recovery")
        || body.label.trim().is_empty()
        || body.label.len() > 160
    {
        return error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "INVALID_PARAM",
            "укажите тип и название набора",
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
    let id = format!("ds{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
    let dir = state.inner.training_root.join("datasets").join(&id);
    let report = match synthetic(&dir, &body.target) {
        Ok(report) => report,
        Err(error) => {
            return error_response(
                StatusCode::UNPROCESSABLE_ENTITY,
                "INVALID_PARAM",
                &error,
                &request_id,
            );
        }
    };
    if let Err(error) = repo
        .insert_dataset(
            &id,
            role.0.key_id,
            &body.target,
            body.label.trim(),
            &id,
            report.examples,
            &json!(report.rejected),
            &report.sha256,
        )
        .await
    {
        let _ = std::fs::remove_dir_all(&dir);
        return internal_error("набор не сохранён", &request_id, &error);
    }
    (
        StatusCode::CREATED,
        Json(json!({
            "id": id,
            "target": body.target,
            "example_count": report.examples,
            "rejected": report.rejected,
            "content_sha256": report.sha256,
        })),
    )
        .into_response()
}
