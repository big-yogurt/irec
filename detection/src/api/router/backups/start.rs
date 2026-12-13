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
use serde_json::json;
use std::sync::Arc;

pub(in crate::api::router) async fn start(
    State(state): State<Arc<AppState>>,
    Extension(role): Extension<AuthRole>,
    Extension(request_id): Extension<RequestId>,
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
    match service.start(role.0.key_id).await {
        Ok(Some(id)) => (
            StatusCode::ACCEPTED,
            Json(json!({"id": id.to_string(), "state": "running"})),
        )
            .into_response(),
        Ok(None) => error_response(
            StatusCode::CONFLICT,
            "BACKUP_RUNNING",
            "резервное копирование уже выполняется",
            &request_id,
        ),
        Err(error) => internal_error(
            "ошибка запуска резервного копирования",
            &request_id,
            &error.to_string(),
        ),
    }
}
