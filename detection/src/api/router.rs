//! HTTPS API управления: камеры, пороги, ключи, журнал, статистика, отчёты,
//! версии модели, запросы на дообучение.
//!
//! Все закрытые операции проходят через auth middleware (проверка ключа),
//! конкретная операция проверяется в хендлере через роль из extension.
//! Коды ошибок: 401 — ключа нет или недействителен; 403 — прав недостаточно;
//! 409 — конфликт версии; 422 — параметры не прошли проверку.

use std::sync::Arc;

use axum::Router;
use axum::routing::{get, post, put};

use super::auth_middleware::auth_middleware;
use super::request_context::request_context;
use super::state::AppState;

mod backups;
mod cameras;
mod events;
mod health;
mod inspect_media;
mod keys;
mod metrics;
mod models;
mod openapi;
mod reports;
mod retrain;
mod session;
mod thresholds;
mod training;

use self::{
    cameras::{
        calibrate, control_frame, control_image, create_camera, deactivate_camera, list_cameras,
        monitor, update_camera,
    },
    events::list_events,
    health::health,
    keys::{create_key, list_keys, renew_key, revoke_key},
    metrics::metrics,
    models::{list_models, publish_model, register_model},
    openapi::openapi,
    reports::{export_report, stats},
    retrain::{create_retrain, list_retrain},
    session::session,
    thresholds::{get_thresholds, put_thresholds},
};

/// Собрать роутер API. Все закрытые маршруты за auth middleware,
/// кроме health (публичный).
pub fn build_router(state: Arc<AppState>) -> Router {
    Router::new()
        // Закрытые операции — журнал и статистика:
        .route("/api/session", get(session))
        .route("/api/metrics", get(metrics))
        .route("/api/events", get(list_events))
        .route("/api/events/export", get(events::export_events))
        .route("/api/events/{id}/image", get(events::diagnostic))
        .route("/api/stats", get(stats))
        .route("/api/report/export", get(export_report))
        // Пороги (инженер):
        .route("/api/thresholds", get(get_thresholds))
        .route("/api/thresholds", put(put_thresholds))
        // Управление ключами (админ):
        .route("/api/keys", get(list_keys))
        .route("/api/keys", post(create_key))
        .route(
            "/api/keys/{id}",
            axum::routing::delete(revoke_key).put(renew_key),
        )
        // Камеры (админ):
        .route("/api/cameras", get(list_cameras).post(create_camera))
        .route(
            "/api/cameras/{ext}/thresholds",
            get(thresholds::get_camera_thresholds).put(thresholds::put_camera_thresholds),
        )
        .route(
            "/api/cameras/{ext}",
            axum::routing::delete(deactivate_camera).patch(update_camera),
        )
        .route(
            "/api/cameras/{ext}/calibration",
            get(control_frame).post(calibrate),
        )
        .route("/api/cameras/{ext}/calibration/frame", get(control_image))
        .route("/api/cameras/{ext}/monitor", get(monitor))
        .route(
            "/api/inspect",
            post(inspect_media::inspect_media)
                .layer(axum::extract::DefaultBodyLimit::max(12 * 1024 * 1024)),
        )
        // Версии модели (админ публикует, все видят):
        .route("/api/models", get(list_models).post(register_model))
        .route("/api/models/{id}/publish", post(publish_model))
        // Запросы на дообучение (инженер):
        .route("/api/retrain", get(list_retrain).post(create_retrain))
        .route(
            "/api/training/datasets",
            get(training::list_datasets).post(training::create_dataset),
        )
        .route(
            "/api/training/jobs",
            get(training::list_jobs).post(training::create_job),
        )
        .route("/api/training/jobs/{id}", get(training::get_job))
        .route(
            "/api/training/jobs/{id}/cancel",
            axum::routing::post(training::cancel_job),
        )
        .route(
            "/api/training/jobs/{id}/restart",
            axum::routing::post(training::restart_job),
        )
        .route(
            "/api/training/jobs/{id}/publish",
            axum::routing::post(training::publish_job),
        )
        .route("/api/backups", post(backups::start))
        .route("/api/backups/{id}", get(backups::status))
        // Middleware авторизации на все закрытые маршруты:
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            auth_middleware,
        ))
        .route("/health", get(health))
        .route("/openapi.json", get(openapi))
        .layer(axum::middleware::from_fn(request_context))
        .with_state(state)
}
