use crate::api::input::ApiJson;
use crate::api::request_context::RequestId;
use crate::api::response::check_role;
use crate::api::response::error_response;
use crate::api::response::forbidden;
use crate::api::response::internal_error;
use crate::api::state::{AppState, AuthRole};
use crate::auth::Operation;
use axum::Extension;
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

#[derive(Deserialize)]
pub(in crate::api::router) struct RetrainCreate {
    event_ids: Vec<i64>,
    comment: Option<String>,
}

pub(in crate::api::router) async fn create_retrain(
    State(state): State<Arc<AppState>>,
    Extension(role): Extension<AuthRole>,
    Extension(request_id): Extension<RequestId>,
    ApiJson(body): ApiJson<RetrainCreate>,
) -> Response {
    let request_id = request_id.into_string();

    if check_role(&role, Operation::RequestRetrain).is_none() {
        return forbidden(&request_id);
    }

    if body.event_ids.is_empty() || body.event_ids.len() > 500 {
        return error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "INVALID_PARAM",
            "укажите от 1 до 500 событий",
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
        .create_retrain_in_scope(
            &body.event_ids,
            &role.0.prefix,
            body.comment.as_deref().unwrap_or(""),
            role.0.cameras.as_deref(),
        )
        .await
    {
        Ok(Some(id)) => (StatusCode::CREATED, Json(json!({ "id": id }))).into_response(),
        Ok(None) if role.0.cameras.is_some() => forbidden(&request_id),
        Ok(None) => error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "INVALID_EVENTS",
            "выбрать указанные события не удалось",
            &request_id,
        ),
        Err(err) => internal_error("ошибка создания запроса", &request_id, &err),
    }
}
