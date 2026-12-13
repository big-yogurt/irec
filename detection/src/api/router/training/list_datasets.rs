use crate::api::request_context::RequestId;
use crate::api::response::{check_role, error_response, forbidden, internal_error};
use crate::api::state::{AppState, AuthRole};
use crate::auth::{Operation, Role};
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde_json::json;
use std::sync::Arc;

pub(in crate::api::router) async fn list_datasets(
    State(state): State<Arc<AppState>>,
    Extension(role): Extension<AuthRole>,
    Extension(request_id): Extension<RequestId>,
) -> Response {
    let request_id = request_id.into_string();
    if check_role(&role, Operation::ViewTraining).is_none() {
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
    let owner = (role.0.role != Role::Admin || role.0.cameras.is_some()).then_some(role.0.key_id);
    match repo.list_datasets(owner).await {
        Ok(datasets) => Json(json!({"datasets": datasets})).into_response(),
        Err(error) => internal_error("не удалось прочитать наборы", &request_id, &error),
    }
}

use axum::http::StatusCode;
