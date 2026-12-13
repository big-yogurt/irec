use crate::api::request_context::RequestId;
use crate::api::response::check_role;
use crate::api::response::forbidden;
use crate::api::state::{AppState, AuthRole};
use crate::auth::Operation;
use axum::Extension;
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use serde_json::json;
use std::sync::Arc;

pub(in crate::api::router) async fn get_thresholds(
    State(state): State<Arc<AppState>>,
    Extension(role): Extension<AuthRole>,
    Extension(request_id): Extension<RequestId>,
) -> Response {
    let request_id = request_id.into_string();

    if check_role(&role, Operation::ViewStats).is_none() {
        return forbidden(&request_id);
    }

    let thresholds = *state.inner.thresholds.lock().unwrap();
    (StatusCode::OK, Json(json!({ "thresholds": thresholds }))).into_response()
}
