use super::StatsQuery;
use crate::api::input::ApiQuery;
use crate::api::request_context::RequestId;
use crate::api::response::check_role;
use crate::api::response::error_response;
use crate::api::response::forbidden;
use crate::api::response::internal_error;
use crate::api::response::now_ms;
use crate::api::state::{AppState, AuthRole};
use crate::auth::Operation;
use axum::Extension;
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use serde_json::json;
use std::sync::Arc;

pub(in crate::api::router) async fn stats(
    State(state): State<Arc<AppState>>,
    Extension(role): Extension<AuthRole>,
    Extension(request_id): Extension<RequestId>,
    ApiQuery(query): ApiQuery<StatsQuery>,
) -> Response {
    let request_id = request_id.into_string();

    if check_role(&role, Operation::ViewStats).is_none() {
        return forbidden(&request_id);
    }

    let Some(repo) = &state.inner.repository else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "DB_UNAVAILABLE",
            "база данных недоступна",
            &request_id,
        );
    };

    match repo
        .stats_in_scope(
            query.from.unwrap_or(0),
            query.to.unwrap_or(now_ms()),
            role.0.cameras.as_deref(),
        )
        .await
    {
        Ok(rows) => {
            let total = rows.iter().map(|row| row.count).sum::<i64>();
            let recovered = rows
                .iter()
                .filter(|row| row.state == "decoded_after_recovery")
                .map(|row| row.count)
                .sum::<i64>();
            let readings = recovered
                + rows
                    .iter()
                    .filter(|row| row.state == "decoded")
                    .map(|row| row.count)
                    .sum::<i64>();
            let recovered_fraction = (readings > 0).then(|| recovered as f64 / readings as f64);
            Json(json!({"rows": rows, "total": total, "recovered_fraction": recovered_fraction}))
                .into_response()
        }
        Err(err) => internal_error("ошибка чтения статистики", &request_id, &err),
    }
}
