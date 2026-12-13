//! Просмотр файла вне производственного контура.
//! Кадр не попадает в журнал, статистику и архив.

use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use base64::{Engine, engine::general_purpose::STANDARD};
use image::ImageEncoder;
use serde_json::{Value, json};

use crate::config::{Settings, Thresholds};
use crate::data::{Frame, PixelFormat};
use crate::decoder::Reader;
use crate::detector::ModelRuntime;
use crate::geometry::{ContourCheck, CropResult, check_contour, order_corners, refine_region};
use crate::preprocess::{Prepare, laplacian_variance};
use crate::recovery_client::RestoreClient;
use crate::repository::ScanEventState;

const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_EDGE: u32 = 4096;

pub struct Inspector {
    models: Arc<ModelRuntime>,
    prep: Prepare,
    decode_prep: Prepare,
    reader: Reader,
    cropper: crate::geometry::Cropper,
    refine_edges: bool,
    require_three_edges: bool,
    thresholds: Arc<Mutex<Thresholds>>,
    restore: Option<RestoreClient>,
}

#[derive(Debug)]
pub enum InspectError {
    Invalid(String),
}

impl Inspector {
    pub fn new(
        settings: &Settings,
        models: Arc<ModelRuntime>,
        thresholds: Arc<Mutex<Thresholds>>,
    ) -> Self {
        let restore = if settings.restore_service.enabled {
            RestoreClient::new(&settings.restore_service).ok()
        } else {
            None
        };
        Self {
            refine_edges: settings.detection.refine_edges,
            require_three_edges: settings.detection.require_three_edges,
            prep: Prepare::new(&crate::config::NormConfig {
                contrast: 1.0,
                ..settings.normalization.clone()
            }),
            decode_prep: Prepare::new(&crate::config::NormConfig {
                target_size: 0,
                ..settings.normalization.clone()
            }),
            reader: Reader::new(
                &settings.recognition,
                settings.recognition.attempt_budget_ms,
            ),
            cropper: crate::geometry::Cropper::with_profile(&settings.rectification),
            models,
            thresholds,
            restore,
        }
    }

    pub async fn inspect(
        &self,
        bytes: &[u8],
        recover: bool,
        generation: u64,
    ) -> Result<Value, InspectError> {
        let image = decode_upload(bytes)?;
        let frame = Frame {
            camera_id: "file".into(),
            captured_at: SystemTime::now(),
            width: image.width(),
            height: image.height(),
            format: PixelFormat::Gray8,
            data: image.into_raw(),
        };
        let thresholds = *self
            .thresholds
            .lock()
            .unwrap_or_else(|lock| lock.into_inner());
        let started = std::time::Instant::now();
        let focus = laplacian_variance(&frame.data, frame.width as usize, frame.height as usize);
        if focus < thresholds.sharpness {
            return Ok(self.reply(
                generation,
                &frame,
                ScanEventState::Blurred,
                Vec::new(),
                started,
                "файл не записан в журнал",
            ));
        }
        let detector_input = self.prep.run(&frame);
        let (detection, version) = self.models.find(&detector_input, thresholds.confidence);
        let mut regions =
            detection.map_err(|_| InspectError::Invalid("модель не ответила".into()))?;
        Prepare::restore_coordinates(&mut regions, &detector_input, &frame);
        regions.retain(|region| {
            region
                .corners
                .iter()
                .all(|point| point.x.is_finite() && point.y.is_finite())
        });
        if self.refine_edges {
            regions.retain_mut(|region| {
                let _ = refine_region(&frame, region);
                !self.require_three_edges || crate::geometry::retain_supported(&frame, region)
            });
        }
        if regions.is_empty() {
            let direct = self.reader.read_frame(&frame);
            let note = if direct.is_empty() {
                "файл не записан в журнал"
            } else {
                "прямое чтение кадра, файл не записан в журнал"
            };
            let mut value = self.reply(
                generation,
                &frame,
                ScanEventState::NoCandidate,
                Vec::new(),
                started,
                note,
            );
            if !direct.is_empty() {
                value["direct_reads"] = json!(direct);
            }
            value["model_version"] = json!(version);
            return Ok(value);
        }
        let decoding = self.decode_prep.run(&frame);
        let mut marks = Vec::new();
        for region in regions.into_iter().take(8) {
            let check = check_contour(&region.corners, frame.width as f32, frame.height as f32);
            let [tl, tr, br, bl] = order_corners(region.corners).map(|point| [point.x, point.y]);
            if check != ContourCheck::Valid {
                marks.push(json!({
                    "state": ScanEventState::InvalidGeometry,
                    "confidence": region.score,
                    "corners": {"tl": tl, "tr": tr, "br": br, "bl": bl},
                }));
                continue;
            }
            let crop = match self.cropper.crop_homography(&decoding, &region) {
                CropResult::Ok(crop) => crop,
                CropResult::Degenerate(_) => {
                    marks.push(json!({"state": ScanEventState::InvalidGeometry, "confidence": region.score}));
                    continue;
                }
            };
            let outcome =
                self.reader
                    .read_with_fallback(&crop, &self.cropper, &decoding, &region, None);
            let mut state = if outcome.text.is_some() {
                ScanEventState::Decoded
            } else {
                ScanEventState::Unreadable
            };
            let mut restored = None;
            if recover
                && state == ScanEventState::Unreadable
                && let Some(client) = &self.restore
            {
                match client.fix_with(&crop, "inspect", 0, true).await {
                    Ok((fixed, trace)) => {
                        let again = self.reader.read_roi(&fixed);
                        if again.text.is_some() {
                            state = ScanEventState::DecodedAfterRecovery;
                            restored = Some((
                                again.text.unwrap_or_default(),
                                again.bytes.unwrap_or_default(),
                                fixed,
                                trace,
                            ));
                        } else {
                            restored = Some((String::new(), Vec::new(), fixed, trace));
                        }
                    }
                    Err(_) => state = ScanEventState::RecoveryTimeout,
                }
            }
            let (code, bytes) = if let Some((text, raw, _, _)) = &restored {
                (
                    if text.is_empty() {
                        outcome.text.clone()
                    } else {
                        Some(text.clone())
                    },
                    if raw.is_empty() {
                        outcome.bytes.clone()
                    } else {
                        Some(raw.clone())
                    },
                )
            } else {
                (outcome.text, outcome.bytes)
            };
            let hex = bytes.as_ref().map(|raw| {
                raw.iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect::<String>()
            });
            let mut mark = json!({
                "state": state,
                "confidence": region.score,
                "code": code,
                "code_hex": hex,
                "code_length": bytes.as_ref().map(Vec::len),
                "corners": {"tl": tl, "tr": tr, "br": br, "bl": bl},
                "crop": jpeg_b64(&crop, 720),
                "restored": restored.as_ref().map(|(_, _, image, _)| jpeg_b64(image, 720)),
            });
            if let Some((_, _, _, Some(trace))) = &restored {
                mark["diagnostics"] = json!({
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
            marks.push(mark);
        }
        let mut value = self.reply(
            generation,
            &frame,
            ScanEventState::NoCandidate,
            marks,
            started,
            "файл не записан в журнал",
        );
        value["model_version"] = json!(version);
        value["recovery_requested"] = json!(recover);
        Ok(value)
    }

    fn reply(
        &self,
        generation: u64,
        frame: &Frame,
        fallback: ScanEventState,
        marks: Vec<Value>,
        started: std::time::Instant,
        note: &str,
    ) -> Value {
        let state = marks
            .first()
            .and_then(|mark| mark.get("state"))
            .cloned()
            .unwrap_or_else(|| json!(fallback));
        json!({
            "inspection": true,
            "persisted": false,
            "camera_id": "file",
            "generation": generation,
            "width": frame.width,
            "height": frame.height,
            "state": state,
            "image": jpeg_b64(frame, 1024),
            "marks": marks,
            "duration_ms": started.elapsed().as_millis(),
            "note": note,
        })
    }
}

pub fn decode_upload(bytes: &[u8]) -> Result<image::GrayImage, InspectError> {
    if bytes.is_empty() || bytes.len() > MAX_BYTES {
        return Err(InspectError::Invalid(
            "размер файла пустой или больше 8 МиБ".into(),
        ));
    }
    let image = image::load_from_memory(bytes)
        .map_err(|_| InspectError::Invalid("файл не открывается как изображение".into()))?;
    if image.width() == 0
        || image.height() == 0
        || image.width() > MAX_EDGE
        || image.height() > MAX_EDGE
    {
        return Err(InspectError::Invalid(
            "сторона изображения должна быть от 1 до 4096".into(),
        ));
    }
    Ok(image.into_luma8())
}

fn jpeg_b64(frame: &Frame, max_edge: u32) -> Option<String> {
    let mut image = image::GrayImage::from_raw(frame.width, frame.height, frame.data.clone())?;
    let edge = image.width().max(image.height());
    if edge > max_edge {
        let scale = max_edge as f32 / edge as f32;
        image = image::imageops::resize(
            &image,
            ((image.width() as f32) * scale).max(1.0) as u32,
            ((image.height() as f32) * scale).max(1.0) as u32,
            image::imageops::FilterType::Triangle,
        );
    }
    let mut buffer = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buffer, 80)
        .write_image(
            image.as_raw(),
            image.width(),
            image.height(),
            image::ExtendedColorType::L8,
        )
        .ok()?;
    Some(STANDARD.encode(buffer))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_empty_and_accepts_png() {
        assert!(decode_upload(&[]).is_err());
        let mut bytes = Vec::new();
        image::GrayImage::from_pixel(4, 4, image::Luma([40]))
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .unwrap();
        let image = decode_upload(&bytes).unwrap();
        assert_eq!(image.dimensions(), (4, 4));
    }
}
