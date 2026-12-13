use crate::api::input::ApiJson;
use crate::api::request_context::RequestId;
use crate::api::response::check_role;
use crate::api::response::error_response;
use crate::api::response::forbidden;
use crate::api::response::internal_error;
use crate::api::state::{AppState, AuthRole};
use crate::auth::Operation;
use crate::config::Thresholds;
use axum::Extension;
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use serde_json::json;
use std::sync::Arc;

pub(in crate::api::router) async fn put_thresholds(
    State(state): State<Arc<AppState>>,
    Extension(role): Extension<AuthRole>,
    Extension(request_id): Extension<RequestId>,
    ApiJson(body): ApiJson<Thresholds>,
) -> Response {
    let request_id = request_id.into_string();

    if check_role(&role, Operation::SetThresholds).is_none() || role.0.cameras.is_some() {
        return forbidden(&request_id);
    }

    // Валидация параметров (422).
    if !(0.0..=1.0).contains(&body.confidence)
        || !body.sharpness.is_finite()
        || body.sharpness < 0.0
    {
        return error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "INVALID_PARAM",
            "порог уверенности должен быть в диапазоне 0..1, порог резкости неотрицателен",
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
    match repo.update_thresholds(body, &role.0.prefix).await {
        Ok(Some(updated)) => {
            let mut current = state.inner.thresholds.lock().unwrap();
            if updated.version > current.version {
                *current = updated;
            }
            Json(json!({ "version": updated.version })).into_response()
        }
        Ok(None) => error_response(
            StatusCode::CONFLICT,
            "VERSION_CONFLICT",
            "настройки изменились, передайте актуальную версию",
            &request_id,
        ),
        Err(error) => internal_error("ошибка записи порогов", &request_id, &error.to_string()),
    }
}
