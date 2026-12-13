use serde::{Deserialize, Serialize};

/// Настройки подключения к PostgreSQL и каталога данных.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DatabaseConfig {
    /// URL подключения к PostgreSQL.
    pub url: String,
    /// Каталог данных (локальный журнал, диагностические файлы).
    pub data_dir: String,
}

impl Default for DatabaseConfig {
    fn default() -> Self {
        Self {
            url: "postgres://postgres:postgres@localhost:5432/vision".into(),
            data_dir: "data".into(),
        }
    }
}

/// Настройки HTTP API сервера.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiConfig {
    /// Адрес привязки HTTP API сервера.
    pub bind: String,
}

impl Default for ApiConfig {
    fn default() -> Self {
        Self {
            bind: "0.0.0.0:8080".into(),
        }
    }
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct DiagnosticConfig {
    pub max_bytes: u64,
    pub retention_days: u32,
    #[serde(default)]
    pub save_successful: bool,
}

impl Default for DiagnosticConfig {
    fn default() -> Self {
        Self {
            max_bytes: 256 * 1024 * 1024,
            retention_days: 7,
            save_successful: false,
        }
    }
}
