use crate::api::input::ApiJson;
use crate::api::input::ApiPath;
use crate::api::request_context::RequestId;
use crate::api::response::check_role;
use crate::api::response::error_response;
use crate::api::response::forbidden;
use crate::api::response::now_ms;
use crate::api::state::{AppState, AuthRole};
use crate::auth::Operation;
use axum::Extension;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use serde::Deserialize;
use std::sync::Arc;

#[derive(Deserialize)]
pub(in crate::api::router) struct KeyRenew {
    expires_at: i64,
}

pub(in crate::api::router) async fn renew_key(
    State(state): State<Arc<AppState>>,
    Extension(role): Extension<AuthRole>,
    Extension(request_id): Extension<RequestId>,
    ApiPath(id): ApiPath<i64>,
    ApiJson(body): ApiJson<KeyRenew>,
) -> Response {
    let request_id = request_id.into_string();
    if check_role(&role, Operation::ManageKeys).is_none() || role.0.cameras.is_some() {
        return forbidden(&request_id);
    }
    if body.expires_at <= now_ms() {
        return error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "INVALID_PARAM",
            "срок действия должен быть в будущем",
            &request_id,
        );
    }
    match state.inner.keys.renew(id, body.expires_at).await {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => error_response(
            StatusCode::NOT_FOUND,
            "NOT_FOUND",
            "активный ключ не найден",
            &request_id,
        ),
        Err(error) => {
            tracing::error!(%request_id, %error, "key renewal failed");
            error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "INTERNAL",
                "не удалось продлить действие ключа",
                &request_id,
            )
        }
    }
}
