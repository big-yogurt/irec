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
use std::sync::Arc;

pub(in crate::api::router) async fn cancel_job(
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
    match repo.request_cancel(id, None).await {
        Ok(true) => Json(json!({"id": id, "cancel_requested": true})).into_response(),
        Ok(false) => error_response(
            StatusCode::CONFLICT,
            "JOB_CLOSED",
            "задание уже завершено",
            &request_id,
        ),
        Err(error) => internal_error("не удалось остановить задание", &request_id, &error),
    }
}
