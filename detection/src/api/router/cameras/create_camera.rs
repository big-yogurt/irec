use crate::api::input::ApiJson;
use crate::api::request_context::RequestId;
use crate::api::response::check_role;
use crate::api::response::error_response;
use crate::api::response::forbidden;
use crate::api::response::internal_error;
use crate::api::state::{AppState, AuthRole};
use crate::auth::Operation;
use axum::Extension;
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

#[derive(Deserialize)]
pub(in crate::api::router) struct CameraCreate {
    external_id: String,
    kind: String,
    address: Option<String>,
    display_name: Option<String>,
    part_type: Option<String>,
}

pub(in crate::api::router) async fn create_camera(
    State(state): State<Arc<AppState>>,
    Extension(role): Extension<AuthRole>,
    Extension(request_id): Extension<RequestId>,
    ApiJson(body): ApiJson<CameraCreate>,
) -> Response {
    let request_id = request_id.into_string();

    if check_role(&role, Operation::ConfigureCameras).is_none() || role.0.cameras.is_some() {
        return forbidden(&request_id);
    }

    if !matches!(body.kind.as_str(), "rtsp" | "gige" | "usb")
        || (body.kind == "usb" && body.address.is_none())
        || body.external_id.trim().is_empty()
        || body.external_id.len() > 128
        || body.external_id.contains(['/', '?', '#'])
        || body.external_id.chars().any(char::is_control)
    {
        return error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "INVALID_PARAM",
            "проверьте идентификатор и тип камеры (rtsp, gige или usb)",
            &request_id,
        );
    }

    let Some(repo) = &state.inner.repository else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "DB_UNAVAILABLE",
            "база данных недоступна",
            &request_id,
        );
    };

    if let Some(address) = body.address {
        if crate::config::CameraConfig::from_address(&body.external_id, &body.kind, &address)
            .is_none()
        {
            return error_response(
                StatusCode::UNPROCESSABLE_ENTITY,
                "INVALID_PARAM",
                "ожидается адрес RTSP без пароля и параметров либо IPv4 камеры GigE или /dev/videoN для USB",
                &request_id,
            );
        }
        return match repo
            .register_source(
                &body.external_id,
                &body.kind,
                body.display_name.as_deref().unwrap_or(&body.external_id),
                body.part_type.as_deref().unwrap_or(""),
                &address,
                &role.0.prefix,
            )
            .await
        {
            Ok(Some(id)) => (StatusCode::CREATED, Json(json!({"id": id}))).into_response(),
            Ok(None) => error_response(
                StatusCode::CONFLICT,
                "CAMERA_EXISTS",
                "идентификатор камеры уже занят",
                &request_id,
            ),
            Err(error) => internal_error(
                "ошибка регистрации источника",
                &request_id,
                &error.to_string(),
            ),
        };
    }

    match repo
        .upsert_camera_by(
            &body.external_id,
            &body.kind,
            body.display_name.as_deref().unwrap_or(""),
            body.part_type.as_deref().unwrap_or(""),
            Some(&role.0.prefix),
        )
        .await
    {
        Ok(id) => (StatusCode::CREATED, Json(json!({ "id": id }))).into_response(),
        Err(err) => internal_error("ошибка регистрации камеры", &request_id, &err),
    }
}
