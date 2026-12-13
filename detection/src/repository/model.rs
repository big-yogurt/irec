//! Доменные типы журнала обработки кадров.
//! Состояния событий должны совпадать с ограничениями схемы PostgreSQL.

use serde::{Deserialize, Serialize};

/// Итоговое состояние события обработки.
/// Другие значения в журнал как итог обработки не записываются.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScanEventState {
    /// Кадр ниже порога резкости. Это не пропуск детектора.
    Blurred,
    /// Детектор не выделил область.
    NoCandidate,
    /// Кандидат есть, четырёхугольник непригоден для гомографии.
    InvalidGeometry,
    /// Область передана на восстановление, ответ ещё не обработан.
    RecoveryPending,
    /// Символ прочитан без восстановления.
    Decoded,
    /// Символ прочитан повторным декодированием после восстановления.
    DecodedAfterRecovery,
    /// Область найдена, чтение не удалось.
    Unreadable,
    /// Время ожидания восстановления истекло.
    RecoveryTimeout,
    /// Техническая ошибка обработки.
    Error,
}

impl ScanEventState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Blurred => "blurred",
            Self::NoCandidate => "no_candidate",
            Self::InvalidGeometry => "invalid_geometry",
            Self::RecoveryPending => "recovery_pending",
            Self::Decoded => "decoded",
            Self::DecodedAfterRecovery => "decoded_after_recovery",
            Self::Unreadable => "unreadable",
            Self::RecoveryTimeout => "recovery_timeout",
            Self::Error => "error",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "blurred" => Some(Self::Blurred),
            "no_candidate" => Some(Self::NoCandidate),
            "invalid_geometry" => Some(Self::InvalidGeometry),
            "recovery_pending" => Some(Self::RecoveryPending),
            "decoded" => Some(Self::Decoded),
            "decoded_after_recovery" => Some(Self::DecodedAfterRecovery),
            "unreadable" => Some(Self::Unreadable),
            "recovery_timeout" => Some(Self::RecoveryTimeout),
            "error" => Some(Self::Error),
            _ => None,
        }
    }
}

/// Кодирование содержимого кода: байты вне UTF-8 не подменяются.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CodeEncoding {
    Utf8,
    Hex,
    Base64,
}

impl ScanEvent {
    /// Заполнить hex и длину из точных байт, не меняя сохранённый текст.
    pub fn fill_payload_view(&mut self) {
        if let Some(bytes) = &self.code_bytes {
            self.code_length = Some(bytes.len() as u32);
            self.code_hex = Some(bytes.iter().map(|byte| format!("{byte:02x}")).collect());
            return;
        }
        let Some(code) = &self.code else {
            return;
        };
        if self.code_encoding == Some(CodeEncoding::Hex)
            && code.len() % 2 == 0
            && code.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            self.code_hex = Some(code.to_ascii_lowercase());
            self.code_length = Some((code.len() / 2) as u32);
        } else {
            self.code_hex = Some(
                code.as_bytes()
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect(),
            );
            self.code_length = Some(code.len() as u32);
        }
    }
}

impl CodeEncoding {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Utf8 => "utf8",
            Self::Hex => "hex",
            Self::Base64 => "base64",
        }
    }
}

/// Четыре угла в координатах исходного кадра: [ВЛ, ВП, НП, НЛ].
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Corners {
    pub tl: [f32; 2],
    pub tr: [f32; 2],
    pub br: [f32; 2],
    pub bl: [f32; 2],
}

/// Событие обработки кадра.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanEvent {
    pub id: Option<i64>,
    pub camera_id: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera_external_id: Option<String>,
    pub frame_index: i64,
    pub captured_at: i64, // unix millis
    pub state: ScanEventState,
    pub corners: Option<Corners>,
    pub code: Option<String>,
    pub code_encoding: Option<CodeEncoding>,
    /// Точные байты. В JSON не сериализуются: клиент получает code_hex.
    #[serde(default, skip_serializing)]
    pub code_bytes: Option<Vec<u8>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_hex: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_length: Option<u32>,
    pub model_version: Option<i32>,
    pub settings_version: Option<i32>,
    pub recovery_request_id: Option<String>,
    pub duration_ms: Option<i32>,
    pub image_path: Option<String>,
    pub error_message: Option<String>,
}

/// Попытка декодирования.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecodeAttempt {
    pub event_id: i64,
    pub attempt_number: i32,
    pub transform: String,
    pub success: bool,
    pub duration_ms: i32,
    pub error_message: Option<String>,
}

/// Фильтр журнала: камера и интервал времени.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ScanFilter {
    pub camera_external_id: Option<String>,
    pub from_unix_millis: Option<i64>,
    pub to_unix_millis: Option<i64>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

/// Строка отчёта за период.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatsRow {
    pub state: String,
    pub count: i64,
    pub fraction: f64,
    pub camera_external_id: Option<String>,
    pub part_type: Option<String>,
}
