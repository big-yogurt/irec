use crate::api::input::ApiPath;
use crate::api::request_context::RequestId;
use crate::api::response::check_role;
use crate::api::response::forbidden;
use crate::api::response::internal_error;
use crate::api::state::{AppState, AuthRole};
use crate::auth::Operation;
use axum::Extension;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use std::sync::Arc;

pub(in crate::api::router) async fn revoke_key(
    State(state): State<Arc<AppState>>,
    Extension(role): Extension<AuthRole>,
    Extension(request_id): Extension<RequestId>,
    ApiPath(id): ApiPath<i64>,
) -> Response {
    let request_id = request_id.into_string();

    if check_role(&role, Operation::ManageKeys).is_none() || role.0.cameras.is_some() {
        return forbidden(&request_id);
    }

    match state.inner.keys.revoke(id).await {
        Ok(()) => (StatusCode::NO_CONTENT,).into_response(),
        Err(err) => internal_error("ошибка отзыва ключа", &request_id, &err),
    }
}
