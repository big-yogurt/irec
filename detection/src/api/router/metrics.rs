use crate::api::request_context::RequestId;
use crate::api::response::forbidden;
use crate::api::state::{AppState, AuthRole};
use crate::auth::Operation;
use axum::Extension;
use axum::Json;
use axum::extract::State;
use axum::response::IntoResponse;
use axum::response::Response;
use std::sync::Arc;

pub(super) async fn metrics(
    State(state): State<Arc<AppState>>,
    Extension(access): Extension<AuthRole>,
    Extension(request_id): Extension<RequestId>,
) -> Response {
    if !access.0.role.allows(Operation::ViewStats) || access.0.cameras.is_some() {
        return forbidden(&request_id.into_string());
    }
    Json(state.inner.metrics.snapshot()).into_response()
}
