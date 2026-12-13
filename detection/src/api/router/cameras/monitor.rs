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
    let edge = frame.width.max(frame.height).max(1);
    let scale = if edge > max {
        max as f32 / edge as f32
    } else {
        1.0
    };
    let width = ((frame.width as f32) * scale).max(1.0) as u32;
    let height = ((frame.height as f32) * scale).max(1.0) as u32;
    let mut bytes = Vec::new();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 85);
    match frame.format {
        crate::data::PixelFormat::Gray8 => {
            let mut image =
                image::GrayImage::from_raw(frame.width, frame.height, frame.data.clone())?;
            if scale < 1.0 {
                image = image::imageops::resize(
                    &image,
                    width,
                    height,
                    image::imageops::FilterType::Triangle,
                );
            }
            encoder.encode_image(&image).ok()?;
        }
        crate::data::PixelFormat::Rgb8 | crate::data::PixelFormat::Bgr8 => {
            let rgb = if frame.format == crate::data::PixelFormat::Bgr8 {
                frame
                    .data
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .flat_map(|pixel| [pixel[2], pixel[1], pixel[0]])
                    .collect()
            } else {
                frame.data.clone()
            };
            let mut image = image::RgbImage::from_raw(frame.width, frame.height, rgb)?;
            if scale < 1.0 {
                image = image::imageops::resize(
                    &image,
                    width,
                    height,
                    image::imageops::FilterType::Triangle,
                );
            }
            encoder.encode_image(&image).ok()?;
        }
    }
    Some(STANDARD.encode(bytes))
}

fn png_b64(bytes: &[u8]) -> Option<String> {
    (!bytes.is_empty()).then(|| STANDARD.encode(bytes))
}

fn detail(mark: &Candidate) -> Value {
    let mut value = json!(mark);
    value["crop"] = json!(mark.crop.as_deref().and_then(|f| jpeg(f, 720)));
    value["restored"] = json!(mark.restored.as_deref().and_then(|f| jpeg(f, 720)));
    if let Some(trace) = &mark.recovery_diagnostics {
        value["diagnostics"] = json!({
            "input": png_b64(&trace.input_png),
            "preprocess": png_b64(&trace.preprocess_png),
            "mask": png_b64(&trace.mask_png),
            "estimated_grid": png_b64(&trace.estimated_grid_png),
            "output": png_b64(&trace.output_png),
            "input_width": trace.input_width,
            "input_height": trace.input_height,
            "output_width": trace.output_width,
            "output_height": trace.output_height,
            "preprocess_ms": trace.preprocess_ms,
            "inference_ms": trace.inference_ms,
            "grid_ms": trace.grid_ms,
            "grid_note": trace.grid_note,
        });
    }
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
    let (process_fps, stream_fps, capture_fps, generation) = state.inner.cameras.rate_view(&id);
    let Some(snapshot) = state.inner.cameras.snapshot(&id) else {
        return (
            [(header::CACHE_CONTROL, "no-store")],
            Json(json!({
                "available": false,
                "generation": generation,
                "process_fps_requested": process_fps,
                "stream_fps_requested": stream_fps,
                "stream_fps_actual": capture_fps,
            })),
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
            value["camera_id"] = json!(id);
            value["mode"] = json!(mode);
            value["reason"] = json!(reason);
            value["generation"] = json!(generation);
            value["process_fps_requested"] = json!(process_fps);
            value["stream_fps_requested"] = json!(stream_fps);
            value["stream_fps_actual"] = json!(capture_fps);
            value["processing_fps"] = value["fps"].clone();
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
