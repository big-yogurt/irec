//! Middleware авторизации API.
//!
//! Проверяет заголовок x-api-key, извлекает роль и кладёт её
//! в request extension. Хендлеры проверяют право на свою операцию
//! через роль из extension (авторизация ресурса — в серверной операции).
//!
//! Коды ошибок: 401 — ключ не предоставлен или недействителен.

use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::middleware::Next;
use axum::response::Response;

use super::request_context::RequestId;
use super::response::error_response;

use super::state::{AppState, AuthRole};

/// Ключ, переданный в заголовке запроса.
pub fn extract_api_key(headers: &HeaderMap) -> Option<String> {
    headers
        .get("x-api-key")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string())
}

/// Middleware: проверить ключ, извлечь роль.
pub async fn auth_middleware(
    State(state): State<Arc<AppState>>,
    mut request: Request,
    next: Next,
) -> Response {
    let request_id = RequestId::from_extensions(request.extensions());

    let Some(key) = extract_api_key(request.headers()) else {
        return unauthorized(&request_id);
    };

    let access = match state.inner.keys.lookup_access(&key).await {
        Ok(Some(access)) => access,
        Ok(None) => return unauthorized(&request_id),
        Err(_) => {
            tracing::warn!(request_id, "API authentication datastore unavailable");
            return error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "AUTH_UNAVAILABLE",
                "проверка ключа временно недоступна",
                &request_id,
            );
        }
    };

    request.extensions_mut().insert(AuthRole(access));
    next.run(request).await
}

fn unauthorized(request_id: &str) -> Response {
    tracing::warn!(request_id, "API authentication denied");
    error_response(
        StatusCode::UNAUTHORIZED,
        "UNAUTHORIZED",
        "ключ не предоставлен или недействителен",
        request_id,
    )
}
