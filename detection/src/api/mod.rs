//! HTTPS API управления: камеры, пороги, ключи, журнал, статистика, отчёты,
//! версии модели, запросы на дообучение.
mod auth_middleware;
mod input;

pub(crate) mod request_context;
mod response;
mod router;
mod state;

pub use crate::config::Thresholds;
pub use auth_middleware::extract_api_key;
pub use router::build_router;
pub use state::{AppState, AuthRole, Inner};
