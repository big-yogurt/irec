//! Декодирование: последовательность попыток RXing
//! и журнал их результатов.
//!
//! Порядок попыток: без дополнительного преобразования;
//! варианты контраста; повороты на 90, 180 и 270 градусов;
//! уменьшение масштаба. Общий предел времени попыток одного кандидата
//! задаётся конфигурацией. По истечении предела оставшиеся попытки
//! не выполняются.
//!
//! Каждая попытка записывается: преобразование, длительность,
//! успех или текст ошибки. Успех без восстановления получает
//! состояние «прочитан».

use std::time::Instant;

use rxing::{BarcodeFormat, DecodeHints};

use super::payload::{decode_multi, decode_single};
use super::transforms::{Variant, materialize, variant_name};

use crate::config::RecognitionConfig;
use crate::data::{Frame, PixelFormat};
use crate::geometry::Cropper;
use crate::repository::{CodeEncoding, DecodeAttempt};

/// Результат одной попытки декодирования.
#[derive(Debug, Clone)]
pub struct AttemptResult {
    /// Имя преобразования (original, rotate90, ...).
    pub transform: String,
    /// Успех или ошибка.
    pub success: bool,
    /// Длительность в миллисекундах.
    pub duration_ms: i32,
    /// Текст ошибки, если попытка не удалась.
    pub error: Option<String>,
}

/// Результат чтения области: текст кода или журнал попыток.
#[derive(Debug)]
pub struct ReadOutcome {
    /// Прочитанный текст или hex (None, если не удалось).
    pub text: Option<String>,
    pub encoding: Option<CodeEncoding>,
    /// Точные байты полезной нагрузки, без обрезки и замены.
    pub bytes: Option<Vec<u8>>,
    /// Журнал всех попыток (для записи в БД).
    pub attempts: Vec<AttemptResult>,
}

pub struct Reader {
    pub(super) cfg: RecognitionConfig,
    /// Общий предел времени попыток одного кандидата, мс.
    pub(super) time_budget_ms: u64,
}

impl Reader {
    pub fn new(cfg: &RecognitionConfig, time_budget_ms: u64) -> Self {
        Self {
            cfg: cfg.clone(),
            time_budget_ms,
        }
    }

    /// Быстрый проход по всему кадру, читает сразу все коды.
    /// Журнал попыток не ведётся (это не кандидаты области кода).
    pub fn read_frame(&self, frame: &Frame) -> Vec<String> {
        let mut hints = self.hints();
        let luma = to_luma(frame);

        for variant in self.variants() {
            let Some((data, width, height)) =
                materialize(&variant, &luma, frame.width, frame.height)
            else {
                continue;
            };

            let texts = decode_multi(data, width, height, &mut hints);
            if !texts.is_empty() {
                return texts;
            }
        }
        Vec::new()
    }

    /// Тщательный проход по обрезанной области, ждём ровно один код.
    /// Ведёт журнал попыток и соблюдает лимит времени.
    pub fn read_roi(&self, frame: &Frame) -> ReadOutcome {
        self.read_candidate(frame, None)
    }

    pub fn read_rectified(&self, crop: &Frame, cropper: &Cropper) -> ReadOutcome {
        self.read_candidate(&cropper.quiet_zone(crop), Some(cropper.symbol_size()))
    }

    fn read_candidate(&self, frame: &Frame, symbol: Option<(usize, usize)>) -> ReadOutcome {
        let mut hints = self.hints();
        let luma = to_luma(frame);
        let mut attempts: Vec<AttemptResult> = Vec::new();
        let start = Instant::now();

        // The extra threshold is useful for uneven illumination on grayscale
        // crops. Skip full-frame scans and already binary restoration masks.
        let mut variants = self.variants();
        if self.cfg.try_harder && luma.iter().any(|&value| value != 0 && value != 255) {
            if let Some((width, height)) = symbol {
                variants.push(Variant::Tight(width, height));
            }
            variants.push(Variant::Local);
            if let Some((width, height)) = symbol {
                variants.push(Variant::TightOtsu(width, height));
            }
        }
        for variant in variants {
            // Лимит времени: по истечении предела оставшиеся попытки
            // не выполняются.
            if start.elapsed().as_millis() >= u128::from(self.time_budget_ms) {
                break;
            }

            let Some((data, width, height)) =
                materialize(&variant, &luma, frame.width, frame.height)
            else {
                attempts.push(AttemptResult {
                    transform: variant_name(&variant).to_string(),
                    success: false,
                    duration_ms: 0,
                    error: Some("не удалось подготовить буфер".into()),
                });
                continue;
            };

            let attempt_start = Instant::now();
            let result = decode_single(data, width, height, &mut hints);
            let duration = attempt_start.elapsed().as_millis() as i32;

            match result {
                Ok((text, encoding, bytes)) => {
                    attempts.push(AttemptResult {
                        transform: variant_name(&variant).to_string(),
                        success: true,
                        duration_ms: duration,
                        error: None,
                    });
                    return ReadOutcome {
                        text: Some(text),
                        encoding: Some(encoding),
                        bytes: Some(bytes),
                        attempts,
                    };
                }
                Err(error) => {
                    attempts.push(AttemptResult {
                        transform: variant_name(&variant).to_string(),
                        success: false,
                        duration_ms: duration,
                        error: Some(error),
                    });
                }
            }
        }

        ReadOutcome {
            text: None,
            encoding: None,
            bytes: None,
            attempts,
        }
    }

    // Формат и опции try_harder / try_invert для RXing
    fn hints(&self) -> DecodeHints {
        DecodeHints {
            PossibleFormats: Some(std::collections::HashSet::from([
                BarcodeFormat::DATA_MATRIX,
            ])),
            TryHarder: self.cfg.try_harder.then_some(true),
            AlsoInverted: self.cfg.try_invert.then_some(true),
            ..Default::default()
        }
    }

    // Порядок попыток, оригинал, затем опциональные уменьшение и повороты
    fn variants(&self) -> Vec<Variant> {
        let mut variants = vec![Variant::Original, Variant::Contrast, Variant::Binarize];
        if self.cfg.try_rotate {
            variants.extend([Variant::Rotate90, Variant::Rotate180, Variant::Rotate270]);
        }
        if self.cfg.try_downscale {
            variants.push(Variant::Downscale);
        }
        variants
    }
}

// Перевод кадра в буфер яркости для rxing
fn to_luma(frame: &Frame) -> Vec<u8> {
    match frame.format {
        PixelFormat::Gray8 => frame.data.clone(),
        PixelFormat::Bgr8 => frame
            .data
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| (0.114 * p[0] as f32 + 0.587 * p[1] as f32 + 0.299 * p[2] as f32) as u8)
            .collect(),
        PixelFormat::Rgb8 => frame
            .data
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| (0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32) as u8)
            .collect(),
    }
}

impl Reader {
    /// Сконвертировать журнал попыток в записи для БД.
    /// event_id подставляется вызывающим.
    pub fn to_db_attempts(&self, attempts: &[AttemptResult], event_id: i64) -> Vec<DecodeAttempt> {
        attempts
            .iter()
            .enumerate()
            .map(|(i, a)| DecodeAttempt {
                event_id,
                attempt_number: i as i32 + 1,
                transform: a.transform.clone(),
                success: a.success,
                duration_ms: a.duration_ms,
                error_message: a.error.clone(),
            })
            .collect()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::time::SystemTime;

    fn read_fixture(bytes: &[u8]) -> ReadOutcome {
        let gray = image::load_from_memory(bytes).unwrap().into_luma8();
        let frame = Frame {
            camera_id: "fixture".into(),
            captured_at: SystemTime::UNIX_EPOCH,
            width: gray.width(),
            height: gray.height(),
            data: gray.into_raw(),
            format: PixelFormat::Gray8,
        };
        Reader::new(&RecognitionConfig::default(), 500).read_roi(&frame)
    }

    #[test]
    fn reads_metallic_crop_with_added_white_margin() {
        let outcome = read_fixture(include_bytes!("../../tests/fixtures/rectified-ecc200.png"));
        assert_eq!(outcome.text.as_deref(), Some("DM-0042-000001"));
        assert_eq!(outcome.encoding, Some(CodeEncoding::Utf8));
        assert!(
            outcome
                .attempts
                .last()
                .is_some_and(|attempt| attempt.success)
        );
    }

    #[test]
    fn preserves_non_utf8_payload_bytes() {
        let outcome = read_fixture(include_bytes!("../../tests/fixtures/binary-ecc200.png"));
        assert_eq!(
            outcome.text.as_deref(),
            Some("ff00fc01fa02f803f604f405f206f007")
        );
        assert_eq!(outcome.encoding, Some(CodeEncoding::Hex));
    }
}
