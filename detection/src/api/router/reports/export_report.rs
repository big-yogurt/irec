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
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use std::sync::Arc;

pub(in crate::api::router) async fn export_report(
    State(state): State<Arc<AppState>>,
    Extension(role): Extension<AuthRole>,
    Extension(request_id): Extension<RequestId>,
    ApiQuery(query): ApiQuery<StatsQuery>,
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
        .export_csv_in_scope(
            query.from.unwrap_or(0),
            query.to.unwrap_or(now_ms()),
            role.0.cameras.as_deref(),
        )
        .await
    {
        Ok(csv) => {
            let filename = format!("report_{}.csv", query.from.unwrap_or(0));
            (
                StatusCode::OK,
                [
                    (
                        axum::http::header::CONTENT_DISPOSITION,
                        format!("attachment; filename=\"{filename}\""),
                    ),
                    (
                        axum::http::header::CONTENT_TYPE,
                        "text/csv; charset=utf-8".to_string(),
                    ),
                ],
                csv,
            )
                .into_response()
        }
        Err(err) => internal_error("ошибка выгрузки отчёта", &request_id, &err),
    }
}
