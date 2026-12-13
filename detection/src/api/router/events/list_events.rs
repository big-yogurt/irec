use crate::api::input::ApiQuery;
use crate::api::request_context::RequestId;
use crate::api::response::check_role;
use crate::api::response::error_response;
use crate::api::response::forbidden;
use crate::api::response::internal_error;
use crate::api::state::{AppState, AuthRole};
use crate::auth::Operation;
use crate::repository::ScanFilter;
use axum::Extension;
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

#[derive(Deserialize)]
pub(in crate::api::router) struct EventsQuery {
    camera: Option<String>,
    from: Option<i64>,
    to: Option<i64>,
    limit: Option<i64>,
    offset: Option<i64>,
    after_revision: Option<i64>,
    after_id: Option<i64>,
}

pub(in crate::api::router) async fn list_events(
    State(state): State<Arc<AppState>>,
    Extension(role): Extension<AuthRole>,
    Extension(request_id): Extension<RequestId>,
    ApiQuery(query): ApiQuery<EventsQuery>,
) -> Response {
    let request_id = request_id.into_string();

    if check_role(&role, Operation::ViewJournal).is_none() {
        return forbidden(&request_id);
    }

    if query
        .camera
        .as_deref()
        .is_some_and(|id| !role.0.allows_camera(id))
    {
        return forbidden(&request_id);
    }
    if !matches!(query.limit.unwrap_or(100), 1..=500)
        || query.offset.unwrap_or(0) < 0
        || query
            .after_revision
            .is_some_and(|r| r < 0 || query.after_id.is_some() || query.offset.unwrap_or(0) != 0)
        || query.from.zip(query.to).is_some_and(|(from, to)| from > to)
    {
        return error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "INVALID_PARAM",
            "некорректный диапазон или параметры страницы",
            &request_id,
        );
    }

    let filter = ScanFilter {
        camera_external_id: query.camera,
        from_unix_millis: query.from,
        to_unix_millis: query.to,
        limit: Some(query.limit.unwrap_or(100)),
        offset: Some(query.offset.unwrap_or(0)),
    };

    let Some(repo) = &state.inner.repository else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "DB_UNAVAILABLE",
            "база данных недоступна",
            &request_id,
        );
    };

    let cameras = role.0.cameras.as_deref();
    if let Some(after_id) = query.after_id {
        return match repo.events_after(after_id, &filter, cameras).await {
            Ok(Some(events)) => Json(json!({ "events": events })).into_response(),
            Ok(None) => error_response(
                StatusCode::NOT_FOUND,
                "CURSOR_NOT_FOUND",
                "событие курсора недоступно",
                &request_id,
            ),
            Err(error) => internal_error("ошибка чтения журнала", &request_id, &error),
        };
    }

    match repo
        .event_page(&filter, cameras, query.after_revision)
        .await
    {
        Ok((_, revision)) if query.after_revision.is_some_and(|cursor| cursor > revision) => {
            error_response(
                StatusCode::NOT_FOUND,
                "CURSOR_NOT_FOUND",
                "ревизия курсора отсутствует в журнале",
                &request_id,
            )
        }
        Ok((events, revision)) => {
            let ids: Vec<_> = events.iter().filter_map(|event| event.id).collect();
            let mut attempts = match repo.page_attempts(&ids).await {
                Ok(attempts) => attempts,
                Err(err) => return internal_error("ошибка чтения попыток", &request_id, &err),
            };
            let rows: Vec<_> = events
                .into_iter()
                .map(|event| {
                    let mut row = json!(event);
                    row["attempts"] = event
                        .id
                        .and_then(|id| attempts.remove(&id))
                        .unwrap_or_else(|| json!([]));
                    row
                })
                .collect();
            Json(json!({ "events": rows, "revision": revision })).into_response()
        }
        Err(err) => internal_error("ошибка чтения журнала", &request_id, &err),
    }
}
