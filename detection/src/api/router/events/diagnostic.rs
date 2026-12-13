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

pub(in crate::api::router) async fn diagnostic(
    State(state): State<Arc<AppState>>,
    Extension(role): Extension<AuthRole>,
    Extension(request_id): Extension<RequestId>,
    ApiPath(id): ApiPath<i64>,
) -> Response {
    let request_id = request_id.into_string();
    if check_role(&role, Operation::ViewJournal).is_none() {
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
    match repo.diagnostic_camera(id).await {
        Ok(Some(camera)) if role.0.allows_camera(&camera) => {}
        Ok(_) if role.0.cameras.is_some() => return forbidden(&request_id),
        Ok(_) => {
            return error_response(
                StatusCode::NOT_FOUND,
                "NOT_FOUND",
                "изображение события недоступно",
                &request_id,
            );
        }
        Err(error) => return internal_error("ошибка чтения изображения", &request_id, &error),
    }
    let diagnostics = repo.diagnostics();
    match tokio::task::spawn_blocking(move || diagnostics.read(id)).await {
        Ok(Ok(bytes)) => (
            [
                (axum::http::header::CONTENT_TYPE, "image/png"),
                (axum::http::header::CACHE_CONTROL, "no-store"),
            ],
            bytes,
        )
            .into_response(),
        _ => error_response(
            StatusCode::NOT_FOUND,
            "NOT_FOUND",
            "изображение события недоступно",
            &request_id,
        ),
    }
}
