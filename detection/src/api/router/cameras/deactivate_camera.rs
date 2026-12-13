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

pub(in crate::api::router) async fn deactivate_camera(
    State(state): State<Arc<AppState>>,
    Extension(role): Extension<AuthRole>,
    Extension(request_id): Extension<RequestId>,
    ApiPath(ext): ApiPath<String>,
) -> Response {
    let request_id = request_id.into_string();

    if check_role(&role, Operation::ConfigureCameras).is_none() || role.0.cameras.is_some() {
        return forbidden(&request_id);
    }

    let Some(repo) = &state.inner.repository else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "DB_UNAVAILABLE",
            "база данных недоступна",
            &request_id,
        );
    };

    // Камеру с журналом удалить нельзя — только деактивировать.
    match repo.deactivate_camera_by(&ext, Some(&role.0.prefix)).await {
        Ok(()) => {
            state.inner.cameras.disable(&ext);
            StatusCode::NO_CONTENT.into_response()
        }
        Err(err) => internal_error("ошибка деактивации камеры", &request_id, &err),
    }
}
