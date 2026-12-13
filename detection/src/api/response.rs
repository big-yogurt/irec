use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Serialize;
use serde_json::json;

use crate::auth::{Operation, Role};

use super::state::AuthRole;

/// Единое представление ошибки (короткий текст причины без стека).
#[derive(Serialize)]
struct ApiError {
    error: serde_json::Value,
}

pub(super) fn error_response(
    status: StatusCode,
    code: &str,
    message: &str,
    request_id: &str,
) -> Response {
    let body = ApiError {
        error: json!({
            "code": code,
            "message": message,
            "request_id": request_id,
        }),
    };
    (status, Json(body)).into_response()
}

pub(super) fn internal_error(message: &str, request_id: &str, error: &str) -> Response {
    tracing::error!(request_id, error, "API operation failed");
    error_response(
        StatusCode::INTERNAL_SERVER_ERROR,
        "INTERNAL",
        message,
        request_id,
    )
}

// --- Вспомогательные функции для хендлеров ---

/// Извлечь роль из extension и проверить право на операцию.
/// Возвращает Some(role) если право есть, иначе None.
pub(super) fn check_role(role: &AuthRole, op: Operation) -> Option<Role> {
    if role.0.role.allows(op) {
        return Some(role.0.role);
    }
    None
}

/// Forbidden-ответ (403).
pub(super) fn forbidden(request_id: &str) -> Response {
    tracing::warn!(request_id, "API authorization denied");
    error_response(
        StatusCode::FORBIDDEN,
        "FORBIDDEN",
        "доступ к операции запрещён",
        request_id,
    )
}

pub(super) fn now_ms() -> i64 {
    (time::OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000) as i64
}
