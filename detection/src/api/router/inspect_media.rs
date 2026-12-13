use std::sync::Arc;

use crate::api::input::ApiJson;
use crate::api::request_context::RequestId;
use crate::api::response::{check_role, error_response, forbidden};
use crate::api::state::{AppState, AuthRole};
use crate::auth::Operation;
use crate::inspect::InspectError;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::api::router) struct InspectRequest {
    image_base64: String,
    #[serde(default)]
    recover: bool,
    #[serde(default)]
    generation: u64,
}

pub(in crate::api::router) async fn inspect_media(
    State(state): State<Arc<AppState>>,
    Extension(role): Extension<AuthRole>,
    Extension(request_id): Extension<RequestId>,
    ApiJson(body): ApiJson<InspectRequest>,
) -> Response {
    let request_id = request_id.into_string();
    if check_role(&role, Operation::ViewStatus).is_none() {
        return forbidden(&request_id);
    }
    let Some(inspector) = &state.inner.inspector else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "MODEL_UNAVAILABLE",
            "просмотр файла недоступен",
            &request_id,
        );
    };
    if body.image_base64.len() > 12 * 1024 * 1024 {
        return error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "INVALID_PARAM",
            "файл больше 8 МиБ",
            &request_id,
        );
    }
    let bytes = match STANDARD.decode(body.image_base64.trim()) {
        Ok(bytes) => bytes,
        Err(_) => {
            return error_response(
                StatusCode::UNPROCESSABLE_ENTITY,
                "INVALID_PARAM",
                "ожидается изображение в base64",
                &request_id,
            );
        }
    };
    match inspector
        .inspect(&bytes, body.recover, body.generation)
        .await
    {
        Ok(value) => Json(value).into_response(),
        Err(InspectError::Invalid(message)) => error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "INVALID_PARAM",
            &message,
            &request_id,
        ),
    }
}
