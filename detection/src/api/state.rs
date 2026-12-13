use std::sync::Arc;

use crate::auth::{Access, ApiKeyService};
use crate::config::Thresholds;

/// Состояние, общее для всех обработчиков.
pub struct AppState {
    pub inner: Arc<Inner>,
}

pub struct Inner {
    /// Репозиторий журнала (заполняется после инициализации БД).
    pub repository: Option<std::sync::Arc<crate::repository::Repository>>,
    /// Сервис ключей.
    pub keys: Arc<ApiKeyService>,
    /// Пороги по умолчанию (обновляются инженером).
    pub thresholds: Arc<std::sync::Mutex<Thresholds>>,
    pub models: Option<Arc<crate::detector::ModelRuntime>>,
    pub cameras: Arc<crate::sources::CameraControl>,
    pub backup: Option<Arc<crate::backup::BackupService>>,
    pub metrics: Arc<crate::pipeline::Stats>,
    pub training_root: std::path::PathBuf,
    pub inspector: Option<std::sync::Arc<crate::inspect::Inspector>>,
}

/// Проверенные полномочия текущего запроса.
#[derive(Clone, Debug)]
pub struct AuthRole(pub Access);
