use std::sync::Arc;
use std::time::Duration;

use axum::Json;
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use serde_json::json;

use crate::api::AppState;

// Keep liveness independent of storage so an outage does not restart the journal writer.
pub(super) async fn health(State(state): State<Arc<AppState>>) -> Response {
    let pool = state
        .inner
        .repository
        .as_ref()
        .and_then(|repo| repo.pool_ref());
    let database_ready = match pool {
        Some(pool) => matches!(
            tokio::time::timeout(
                Duration::from_millis(500),
                sqlx::query_scalar::<_, i64>("SELECT revision FROM vision.event_clock")
                    .fetch_one(pool)
            )
            .await,
            Ok(Ok(_))
        ),
        None => false,
    };
    let version = state
        .inner
        .models
        .as_ref()
        .and_then(|model| model.version());
    Json(json!({ "status": "ok", "database_ready": database_ready, "model_version": version }))
        .into_response()
}
