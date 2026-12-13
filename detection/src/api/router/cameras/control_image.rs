use crate::api::input::ApiPath;
use crate::api::request_context::RequestId;
use crate::api::response::check_role;
use crate::api::response::error_response;
use crate::api::response::forbidden;
use crate::api::state::{AppState, AuthRole};
use crate::auth::Operation;
use axum::Extension;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use std::sync::Arc;

pub(in crate::api::router) async fn control_image(
    State(state): State<Arc<AppState>>,
    Extension(role): Extension<AuthRole>,
    Extension(request_id): Extension<RequestId>,
    ApiPath(id): ApiPath<String>,
) -> Response {
    let request_id = request_id.into_string();
    if check_role(&role, Operation::ConfigureCameras).is_none() || !role.0.allows_camera(&id) {
        return forbidden(&request_id);
    }
    let Some(frame) = state.inner.cameras.control_image(&id) else {
        return error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "NO_CONTROL_FRAME",
            "свежий контрольный кадр недоступен",
            &request_id,
        );
    };
    let encoded = tokio::task::spawn_blocking(move || {
        use image::ImageEncoder;
        let gray = crate::preprocess::Prepare::grayscale(&frame);
        let mut bytes = Vec::new();
        image::codecs::png::PngEncoder::new(&mut bytes).write_image(
            &gray.data,
            gray.width,
            gray.height,
            image::ExtendedColorType::L8,
        )?;
        Ok::<_, image::ImageError>(bytes)
    })
    .await;
    match encoded {
        Ok(Ok(bytes)) => (
            [
                (axum::http::header::CONTENT_TYPE, "image/png"),
                (axum::http::header::CACHE_CONTROL, "no-store"),
            ],
            bytes,
        )
            .into_response(),
        _ => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "INTERNAL",
            "ошибка кодирования контрольного кадра",
            &request_id,
        ),
    }
}
