use crate::api::input::ApiJson;
use crate::api::input::ApiPath;
use crate::api::request_context::RequestId;
use crate::api::response::check_role;
use crate::api::response::error_response;
use crate::api::response::forbidden;
use crate::api::response::internal_error;
use crate::api::state::{AppState, AuthRole};
use crate::auth::Operation;
use crate::detector::PublishError;
use axum::Extension;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use serde::Deserialize;
use std::sync::Arc;

#[derive(Deserialize)]
pub(in crate::api::router) struct ModelPublish {
    control_image: String,
}

pub(in crate::api::router) async fn publish_model(
    State(state): State<Arc<AppState>>,
    Extension(role): Extension<AuthRole>,
    Extension(request_id): Extension<RequestId>,
    ApiPath(id): ApiPath<i64>,
    ApiJson(body): ApiJson<ModelPublish>,
) -> Response {
    let request_id = request_id.into_string();

    if check_role(&role, Operation::PublishModel).is_none() || role.0.cameras.is_some() {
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

    let Some(runtime) = &state.inner.models else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "MODEL_RUNTIME_UNAVAILABLE",
            "сервис детекции недоступен",
            &request_id,
        );
    };
    let confidence = state.inner.thresholds.lock().unwrap().confidence;
    match runtime
        .publish(
            repo.clone(),
            id,
            role.0.prefix,
            body.control_image,
            confidence,
        )
        .await
    {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(PublishError::Missing) => error_response(
            StatusCode::NOT_FOUND,
            "NOT_FOUND",
            "модель не найдена",
            &request_id,
        ),
        Err(PublishError::AlreadyPublished) => error_response(
            StatusCode::CONFLICT,
            "ALREADY_PUBLISHED",
            "модель уже опубликована",
            &request_id,
        ),
        Err(PublishError::Invalid(error)) => {
            tracing::warn!(%request_id, %error, "model check failed");
            error_response(
                StatusCode::UNPROCESSABLE_ENTITY,
                "MODEL_CHECK_FAILED",
                "проверьте итоговый файл, тензоры и контрольный кадр",
                &request_id,
            )
        }
        Err(error) => internal_error("ошибка публикации модели", &request_id, &error.to_string()),
    }
}
