use crate::api::request_context::RequestId;
use crate::api::response::check_role;
use crate::api::response::error_response;
use crate::api::response::forbidden;
use crate::api::response::internal_error;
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

#[derive(serde::Deserialize)]
pub(in crate::api::router) struct CameraQuery {
    #[serde(default)]
    usb_modes: bool,
}

pub(in crate::api::router) async fn list_cameras(
    crate::api::input::ApiQuery(query): crate::api::input::ApiQuery<CameraQuery>,
    State(state): State<Arc<AppState>>,
    Extension(role): Extension<AuthRole>,
    Extension(request_id): Extension<RequestId>,
) -> Response {
    let request_id = request_id.into_string();

    if check_role(&role, Operation::ViewStatus).is_none() {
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

    match repo.list_cameras().await {
        Ok(mut cams) => {
            cams.retain(|camera| role.0.allows_camera(&camera.external_id));
            let cameras = cams
                .into_iter()
                .map(|camera| {
                    let (mode, reason) = state.inner.cameras.status(&camera.external_id);
                    let mut value = serde_json::to_value(&camera).unwrap_or_default();
                    value["monitor_allowed"] =
                        json!(super::monitor::allowed(&role, &camera.external_id));
                    value["mode"] = json!(mode);
                    value["reason"] = json!(reason);
                    value
                })
                .collect::<Vec<_>>();
            let mut result = json!({ "cameras": cameras });
            if check_role(&role, Operation::ConfigureCameras).is_some() && role.0.cameras.is_none()
            {
                let nodes = crate::sources::usb_devices();
                if query.usb_modes {
                    result["usb_modes"] = json!(crate::sources::usb_modes(&nodes).await);
                }
                result["usb_devices"] = json!(nodes);
            }
            Json(result).into_response()
        }
        Err(err) => internal_error("ошибка чтения камер", &request_id, &err),
    }
}
