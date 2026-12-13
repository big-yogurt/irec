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
pub(in crate::api::router) struct ModelRegister {
    checksum: String,
    file_path: String,
    input_shape: String,
    output_shape: String,
}

pub(in crate::api::router) async fn register_model(
    State(state): State<Arc<AppState>>,
    Extension(role): Extension<AuthRole>,
    Extension(request_id): Extension<RequestId>,
    ApiJson(body): ApiJson<ModelRegister>,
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

    match repo
        .register_model(
            &body.checksum,
            &body.file_path,
            &body.input_shape,
            &body.output_shape,
        )
        .await
    {
        Ok(id) => (StatusCode::CREATED, Json(json!({ "id": id }))).into_response(),
        Err(err) => internal_error("ошибка регистрации модели", &request_id, &err),
    }
}
