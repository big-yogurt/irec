use super::job_json;
use crate::api::input::ApiPath;
use crate::api::request_context::RequestId;
use crate::api::response::{check_role, error_response, forbidden, internal_error};
use crate::api::state::{AppState, AuthRole};
use crate::auth::{Operation, Role};
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use std::sync::Arc;

pub(in crate::api::router) async fn get_job(
    State(state): State<Arc<AppState>>,
    Extension(role): Extension<AuthRole>,
    Extension(request_id): Extension<RequestId>,
    ApiPath(id): ApiPath<i64>,
) -> Response {
    let request_id = request_id.into_string();
    if check_role(&role, Operation::ViewTraining).is_none() {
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
    match repo.training_job(id).await {
        Ok(Some(job))
            if role.0.role == Role::Admin && role.0.cameras.is_none()
                || job.owner_key_id == role.0.key_id =>
        {
            Json(job_json(&job)).into_response()
        }
        Ok(Some(_)) => forbidden(&request_id),
        Ok(None) => error_response(
            StatusCode::NOT_FOUND,
            "NOT_FOUND",
            "задание не найдено",
            &request_id,
        ),
        Err(error) => internal_error("не удалось прочитать задание", &request_id, &error),
    }
}
