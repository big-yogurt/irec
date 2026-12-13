//! Типы для управления камерами, версиями модели и запросами на дообучение.

use serde::{Deserialize, Serialize};

/// Запись камеры.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CameraRecord {
    pub id: i64,
    pub external_id: String,
    pub kind: String,
    pub display_name: String,
    pub part_type: String,
    pub calibration: serde_json::Value,
    pub settings_version: i32,
    pub active: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub process_fps: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream_fps: Option<f64>,
}

/// Версия модели детекции.
/// Публикация выполняется в два шага: проверка контрольной суммы,
/// формы тензоров и контрольного изображения; затем переключение
/// новых кадров на новую сессию.
#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct ModelVersion {
    pub id: i64,
    pub version: i32,
    pub checksum: String,
    pub file_path: String,
    pub input_shape: String,
    pub output_shape: String,
    /// NULL — не опубликована.
    pub published_at: Option<i64>,
    /// Префикс ключа администратора, опубликовавшего модель.
    pub published_by: Option<String>,
}

/// Запрос на дообучение от инженера.
/// Запрос не запускает обучение в рабочем сервисе.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RetrainRequest {
    pub id: i64,
    pub event_ids: Vec<i64>,
    pub requested_by: String,
    pub comment: String,
    pub created_at: i64,
    pub fulfilled_at: Option<i64>,
}
