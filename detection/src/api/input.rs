use axum::Json;
use axum::extract::{FromRequest, FromRequestParts, Path, Query, Request};
use axum::http::{StatusCode, request::Parts};
use axum::response::Response;
use serde::de::DeserializeOwned;

use super::request_context::RequestId;
use super::response::error_response;

pub(super) struct ApiJson<T>(pub T);
pub(super) struct ApiPath<T>(pub T);
pub(super) struct ApiQuery<T>(pub T);

impl<S: Send + Sync, T: DeserializeOwned> FromRequest<S> for ApiJson<T> {
    type Rejection = Response;

    async fn from_request(request: Request, state: &S) -> Result<Self, Self::Rejection> {
        let request_id = RequestId::from_extensions(request.extensions());
        Json::<T>::from_request(request, state)
            .await
            .map(|Json(value)| Self(value))
            .map_err(|error| {
                if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
                    error_response(
                        StatusCode::PAYLOAD_TOO_LARGE,
                        "PAYLOAD_TOO_LARGE",
                        "тело запроса слишком большое",
                        &request_id,
                    )
                } else {
                    invalid_input("некорректное тело JSON-запроса", &request_id)
                }
            })
    }
}

impl<S: Send + Sync, T: DeserializeOwned + Send> FromRequestParts<S> for ApiPath<T> {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let request_id = RequestId::from_extensions(&parts.extensions);
        Path::<T>::from_request_parts(parts, state)
            .await
            .map(|Path(value)| Self(value))
            .map_err(|_| invalid_input("некорректный параметр пути", &request_id))
    }
}

impl<S: Send + Sync, T: DeserializeOwned> FromRequestParts<S> for ApiQuery<T> {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let request_id = RequestId::from_extensions(&parts.extensions);
        Query::<T>::from_request_parts(parts, state)
            .await
            .map(|Query(value)| Self(value))
            .map_err(|_| invalid_input("некорректный параметр запроса", &request_id))
    }
}

fn invalid_input(message: &str, request_id: &str) -> Response {
    error_response(
        StatusCode::UNPROCESSABLE_ENTITY,
        "INVALID_PARAM",
        message,
        request_id,
    )
}
