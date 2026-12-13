use crate::api::input::ApiQuery;
use crate::api::request_context::RequestId;
use crate::api::response::{check_role, error_response, forbidden, internal_error, now_ms};
use crate::api::state::{AppState, AuthRole};
use crate::auth::Operation;
use axum::Extension;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use std::sync::Arc;

#[derive(Deserialize)]
pub(in crate::api::router) struct EventExportQuery {
    from: Option<i64>,
    to: Option<i64>,
}

pub(in crate::api::router) async fn export_events(
    State(state): State<Arc<AppState>>,
    Extension(role): Extension<AuthRole>,
    Extension(request_id): Extension<RequestId>,
    ApiQuery(query): ApiQuery<EventExportQuery>,
) -> Response {
    let request_id = request_id.into_string();
    if check_role(&role, Operation::ExportReport).is_none() {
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
        .export_event_csv_in_scope(
            query.from.unwrap_or(0),
            query.to.unwrap_or(now_ms()),
            role.0.cameras.as_deref(),
        )
        .await
    {
        Ok(csv) => (
            StatusCode::OK,
            [
                (
                    axum::http::header::CONTENT_DISPOSITION,
                    "attachment; filename=\"events.csv\"".to_string(),
                ),
                (
                    axum::http::header::CONTENT_TYPE,
                    "text/csv; charset=utf-8".to_string(),
                ),
            ],
            csv,
        )
            .into_response(),
        Err(error) => internal_error("ошибка выгрузки журнала", &request_id, &error),
    }
}
