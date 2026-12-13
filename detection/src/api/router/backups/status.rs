use crate::api::input::ApiPath;
use crate::api::request_context::RequestId;
use crate::api::response::check_role;
use crate::api::response::error_response;
use crate::api::response::forbidden;
use crate::api::response::internal_error;
use crate::api::state::{AppState, AuthRole};
use crate::auth::Operation;
use crate::auth::Role;
use axum::Extension;
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use std::sync::Arc;
use uuid::Uuid;

pub(in crate::api::router) async fn status(
    State(state): State<Arc<AppState>>,
    Extension(role): Extension<AuthRole>,
    Extension(request_id): Extension<RequestId>,
    ApiPath(id): ApiPath<String>,
) -> Response {
    let request_id = request_id.into_string();
    if check_role(&role, Operation::CreateBackup) != Some(Role::Admin) || role.0.cameras.is_some() {
        return forbidden(&request_id);
    }
    let Some(service) = &state.inner.backup else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "BACKUP_UNAVAILABLE",
            "сервис резервного копирования недоступен",
            &request_id,
        );
    };
    let Ok(id) = Uuid::parse_str(&id) else {
        return error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "INVALID_ID",
            "некорректный идентификатор задания",
            &request_id,
        );
    };
    match service.get(id, role.0.key_id).await {
        Ok(Some(job)) => Json(job).into_response(),
        Ok(None) => error_response(
            StatusCode::NOT_FOUND,
            "NOT_FOUND",
            "задание резервного копирования недоступно",
            &request_id,
        ),
        Err(error) => internal_error("ошибка чтения задания", &request_id, &error.to_string()),
    }
}
