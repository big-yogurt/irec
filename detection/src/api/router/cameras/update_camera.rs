use crate::api::input::{ApiJson, ApiPath};
use crate::api::request_context::RequestId;
use crate::api::response::{check_role, error_response, forbidden, internal_error};
use crate::api::state::{AppState, AuthRole};
use crate::auth::Operation;
use crate::repository::{SourcePatch, SourceUpdate};
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

#[derive(Deserialize)]
pub(in crate::api::router) struct CameraPatch {
    expected_revision: i32,
    address: Option<String>,
    process_fps: Option<f64>,
    stream_fps: Option<f64>,
    display_name: Option<String>,
}

pub(in crate::api::router) async fn update_camera(
    State(state): State<Arc<AppState>>,
    Extension(role): Extension<AuthRole>,
    Extension(request_id): Extension<RequestId>,
    ApiPath(external_id): ApiPath<String>,
    ApiJson(body): ApiJson<CameraPatch>,
) -> Response {
    let request_id = request_id.into_string();
    if check_role(&role, Operation::ConfigureCameras).is_none() || role.0.cameras.is_some() {
        return forbidden(&request_id);
    }
    if body.expected_revision < 1
        || body
            .display_name
            .as_ref()
            .is_some_and(|name| name.trim().is_empty() || name.len() > 160)
        || body
            .address
            .as_ref()
            .is_some_and(|address| address.len() > 2048)
    {
        return error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "INVALID_PARAM",
            "проверьте ревизию, адрес и название камеры",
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
    let patch = SourcePatch {
        expected_revision: body.expected_revision,
        address: body.address,
        process_fps: body.process_fps,
        stream_fps: body.stream_fps,
        display_name: body.display_name.map(|name| name.trim().to_owned()),
    };
    match repo
        .update_source(&external_id, &patch, &role.0.prefix)
        .await
    {
        Ok(SourceUpdate::Saved {
            id,
            revision,
            address,
            process_fps,
            stream_fps,
            calibration_reset,
            kind,
        }) => {
            if calibration_reset {
                state.inner.cameras.quarantine(&external_id);
            }
            state
                .inner
                .cameras
                .set_rates(&external_id, process_fps, stream_fps);
            state.inner.cameras.notify_camera(&external_id, revision);
            Json(json!({
                "id": id,
                "external_id": external_id,
                "kind": kind,
                "revision": revision,
                "address": address,
                "process_fps": process_fps,
                "stream_fps": stream_fps,
                "calibration_reset": calibration_reset,
                "note": if calibration_reset {
                    "Источник или размер изменились. Подтвердите калибровку заново."
                } else {
                    "Темп обновлён, калибровка сохранена. Частота потока — запрошенная, фактическая видна в мониторинге."
                }
            }))
            .into_response()
        }
        Ok(SourceUpdate::Missing) => error_response(
            StatusCode::NOT_FOUND,
            "NOT_FOUND",
            "камера не найдена",
            &request_id,
        ),
        Ok(SourceUpdate::Conflict { revision }) => (
            StatusCode::CONFLICT,
            Json(json!({
                "error": {
                    "code": "REVISION_CONFLICT",
                    "message": "камеру уже изменили",
                    "request_id": request_id,
                    "revision": revision,
                }
            })),
        )
            .into_response(),
        Ok(SourceUpdate::Invalid) => error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "INVALID_PARAM",
            "адрес или частота не подходят для этого источника",
            &request_id,
        ),
        Err(error) => internal_error("ошибка обновления камеры", &request_id, &error),
    }
}
