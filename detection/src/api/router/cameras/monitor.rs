use crate::api::input::ApiPath;
use crate::api::request_context::RequestId;
use crate::api::response::{check_role, error_response, forbidden};
use crate::api::state::{AppState, AuthRole};
use crate::auth::Operation;
use crate::data::Frame;
use crate::sources::{Candidate, Snapshot};
use axum::{
    Extension, Json,
    extract::State,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::sync::Arc;
use tokio::sync::Semaphore;

static ENCODERS: Semaphore = Semaphore::const_new(3);

pub(super) fn allowed(role: &AuthRole, id: &str) -> bool {
    role.0.allows_camera(id)
        && check_role(role, Operation::ViewStatus).is_some()
        && (check_role(role, Operation::ConfigureCameras).is_some()
            || std::env::var("IREC_MONITOR_CAMERAS").is_ok_and(|list| {
                list.split(',')
                    .any(|name| !name.trim().is_empty() && name.trim() == id)
            }))
}

fn jpeg(frame: &Frame, max: u32) -> Option<String> {
    let gray = crate::preprocess::Prepare::grayscale(frame);
    let mut image = image::GrayImage::from_raw(gray.width, gray.height, gray.data)?;
    if image.width().max(image.height()) > max {
        let scale = max as f64 / image.width().max(image.height()) as f64;
        image = image::imageops::resize(
            &image,
            ((image.width() as f64 * scale) as u32).max(1),
            ((image.height() as f64 * scale) as u32).max(1),
            image::imageops::FilterType::Nearest,
        );
    }
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 85)
        .encode_image(&image)
        .ok()?;
    Some(STANDARD.encode(bytes))
}

fn detail(mark: &Candidate) -> Value {
    let mut value = json!(mark);
    value["crop"] = json!(mark.crop.as_deref().and_then(|f| jpeg(f, 320)));
    value["restored"] = json!(mark.restored.as_deref().and_then(|f| jpeg(f, 320)));
    value
}

fn encode(s: Snapshot) -> Option<Value> {
    let image = jpeg(&s.image, 1024)?;
    Some(
        json!({"image":image,"width":s.image.width,"height":s.image.height,
        "captured_at":s.image.captured_at.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as u64,
        "index":s.index,"fps":s.fps,"marks":s.marks.iter().map(detail).collect::<Vec<_>>(),
        "recovery":s.recovery.as_ref().map(detail)}),
    )
}

pub(in crate::api::router) async fn monitor(
    State(state): State<Arc<AppState>>,
    Extension(role): Extension<AuthRole>,
    Extension(request_id): Extension<RequestId>,
    ApiPath(id): ApiPath<String>,
) -> Response {
    let request_id = request_id.into_string();
    if !allowed(&role, &id) {
        return forbidden(&request_id);
    }
    let Some(snapshot) = state.inner.cameras.snapshot(&id) else {
        return (
            [(header::CACHE_CONTROL, "no-store")],
            Json(json!({"available":false})),
        )
            .into_response();
    };
    let Ok(permit) = ENCODERS.try_acquire() else {
        return error_response(
            StatusCode::TOO_MANY_REQUESTS,
            "BUSY",
            "Кодировщик занят",
            &request_id,
        );
    };
    let (mode, reason) = state.inner.cameras.status(&id);
    match tokio::task::spawn_blocking(move || {
        let _permit = permit;
        encode(snapshot)
    })
    .await
    {
        Ok(Some(mut value)) => {
            value["available"] = json!(true);
            value["mode"] = json!(mode);
            value["reason"] = json!(reason);
            ([(header::CACHE_CONTROL, "private, no-store")], Json(value)).into_response()
        }
        _ => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "INTERNAL",
            "Ошибка подготовки кадра",
            &request_id,
        ),
    }
}
