use crate::api::input::ApiJson;
use crate::api::input::ApiPath;
use crate::api::request_context::RequestId;
use crate::api::response::check_role;
use crate::api::response::error_response;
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

pub(in crate::api::router) async fn calibrate(
    State(state): State<Arc<AppState>>,
    Extension(role): Extension<AuthRole>,
    Extension(request_id): Extension<RequestId>,
    ApiPath(id): ApiPath<String>,
    ApiJson(calibration): ApiJson<crate::config::Calibration>,
) -> Response {
    let request_id = request_id.into_string();
    if check_role(&role, Operation::ConfigureCameras).is_none() || !role.0.allows_camera(&id) {
        return forbidden(&request_id);
    }
    if !state.inner.cameras.validate(&id, calibration) {
        return error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "INVALID_CALIBRATION",
            "проверьте контрольный кадр, зону, экспозицию и положение",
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
    match repo
        .calibrate_camera(&id, calibration, &role.0.prefix)
        .await
    {
        Ok(true) => {
            state.inner.cameras.calibrate(&id, calibration);
            StatusCode::NO_CONTENT.into_response()
        }
        Ok(false) => error_response(
            StatusCode::NOT_FOUND,
            "NOT_FOUND",
            "камера не найдена",
            &request_id,
        ),
        Err(error) => internal_error("ошибка записи калибровки", &request_id, &error.to_string()),
    }
}
