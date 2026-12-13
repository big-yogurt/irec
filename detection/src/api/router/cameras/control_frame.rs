use crate::api::input::ApiPath;
use crate::api::request_context::RequestId;
use crate::api::response::check_role;
use crate::api::response::error_response;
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

pub(in crate::api::router) async fn control_frame(
    State(state): State<Arc<AppState>>,
    Extension(role): Extension<AuthRole>,
    Extension(request_id): Extension<RequestId>,
    ApiPath(id): ApiPath<String>,
) -> Response {
    let request_id = request_id.into_string();
    if check_role(&role, Operation::ConfigureCameras).is_none() || !role.0.allows_camera(&id) {
        return forbidden(&request_id);
    }
    match state.inner.cameras.control_frame(&id) {
        Some(frame) => Json(json!({"frame": frame})).into_response(),
        None => error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "NO_CONTROL_FRAME",
            "свежий контрольный кадр недоступен",
            &request_id,
        ),
    }
}
