use crate::api::state::AuthRole;
use axum::Extension;
use axum::Json;
use axum::response::IntoResponse;
use serde_json::json;

pub(super) async fn session(Extension(access): Extension<AuthRole>) -> impl IntoResponse {
    Json(json!({ "role": access.0.role, "all_cameras": access.0.cameras.is_none() }))
}
