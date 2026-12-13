use crate::api::input::ApiJson;
use crate::api::request_context::RequestId;
use crate::api::response::check_role;
use crate::api::response::error_response;
use crate::api::response::forbidden;
use crate::api::response::internal_error;
use crate::api::response::now_ms;
use crate::api::state::{AppState, AuthRole};
use crate::auth::Operation;
use axum::Extension;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

#[derive(Deserialize)]
pub(in crate::api::router) struct KeyCreate {
    role: String,
    owner_label: String,
    expires_at: Option<i64>,
    cameras: Option<Vec<String>>,
}

pub(in crate::api::router) async fn create_key(
    State(state): State<Arc<AppState>>,
    Extension(role): Extension<AuthRole>,
    Extension(request_id): Extension<RequestId>,
    ApiJson(body): ApiJson<KeyCreate>,
) -> Response {
    let request_id = request_id.into_string();

    if check_role(&role, Operation::ManageKeys).is_none() || role.0.cameras.is_some() {
        return forbidden(&request_id);
    }

    if crate::auth::Role::parse(&body.role).is_none()
        || body.owner_label.trim().is_empty()
        || body.expires_at.is_some_and(|expiry| expiry <= now_ms())
    {
        return error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "INVALID_PARAM",
            "проверьте роль, подпись и срок действия ключа",
            &request_id,
        );
    }

    match state
        .inner
        .keys
        .create_scoped(
            &body.role,
            &body.owner_label,
            body.expires_at,
            body.cameras.as_deref(),
        )
        .await
    {
        Ok(key) => {
            // Открытое значение показывается только один раз.
            (
                StatusCode::CREATED,
                axum::response::Json(json!({
                    "key": key.value,
                    "prefix": key.prefix,
                    "role": body.role,
                })),
            )
                .into_response()
        }
        Err(err) => internal_error("ошибка выпуска ключа", &request_id, &err),
    }
}
