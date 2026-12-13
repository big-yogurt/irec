use std::time::Instant;

use axum::extract::{MatchedPath, Request};
use axum::http::{Extensions, HeaderValue};
use axum::middleware::Next;
use axum::response::Response;
use tracing::Instrument;
use uuid::Uuid;

#[derive(Clone)]
pub(super) struct RequestId(String);

impl RequestId {
    pub(super) fn from_extensions(extensions: &Extensions) -> String {
        extensions
            .get::<Self>()
            .map_or_else(Self::generate, |id| id.0.clone())
    }

    pub(super) fn into_string(self) -> String {
        self.0
    }

    fn generate() -> String {
        Uuid::new_v4().to_string()
    }
}

pub(crate) async fn request_context(mut request: Request, next: Next) -> Response {
    let id = RequestId::generate();
    let route = request
        .extensions()
        .get::<MatchedPath>()
        .map_or("<unmatched>", MatchedPath::as_str);
    let span =
        tracing::info_span!("http_request", request_id = %id, method = %request.method(), route);
    let started = Instant::now();
    request.extensions_mut().insert(RequestId(id.clone()));
    async move {
        let mut response = next.run(request).await;
        if let Ok(value) = HeaderValue::from_str(&id) {
            response.headers_mut().insert("x-request-id", value);
        }
        tracing::debug!(
            status = response.status().as_u16(),
            duration_ms = started.elapsed().as_millis(),
            "HTTP request finished"
        );
        response
    }
    .instrument(span)
    .await
}
