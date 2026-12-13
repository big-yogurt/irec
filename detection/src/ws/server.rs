use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::{
    State,
    ws::{Message, WebSocket, WebSocketUpgrade},
};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use serde::Serialize;
use tokio::net::TcpListener;
use tokio::sync::broadcast;

use crate::auth::{ApiKeyService, Operation};
use crate::config::WebSocketConfig;
use crate::error::Result;

const CHANNEL_CAPACITY: usize = 256;
const VALIDATION_INTERVAL: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Serialize)]
pub struct EventMessage {
    event: crate::repository::ScanEvent,
    #[serde(skip_serializing_if = "Option::is_none")]
    notification: Option<&'static str>,
}

impl EventMessage {
    pub fn new(event: crate::repository::ScanEvent, recurring_failure: bool) -> Self {
        Self {
            event,
            notification: recurring_failure.then_some("repeated_localization_failure"),
        }
    }

    fn camera(&self) -> Option<&str> {
        self.event.camera_external_id.as_deref()
    }
}

#[derive(Clone)]
struct SubscriptionState {
    tx: broadcast::Sender<EventMessage>,
    keys: Option<Arc<ApiKeyService>>,
}

pub struct CodeServer {
    tx: broadcast::Sender<EventMessage>,
    server: tokio::task::JoinHandle<()>,
}

impl CodeServer {
    pub async fn start(cfg: &WebSocketConfig, keys: Option<Arc<ApiKeyService>>) -> Result<Self> {
        let (tx, _) = broadcast::channel(CHANNEL_CAPACITY);
        let ip = if cfg.loopback_only {
            [127, 0, 0, 1]
        } else {
            [0, 0, 0, 0]
        };
        let addr = SocketAddr::from((ip, cfg.port));
        let listener = TcpListener::bind(addr).await?;
        let state = SubscriptionState {
            tx: tx.clone(),
            keys,
        };
        let router = axum::Router::new()
            .route("/", get(upgrade))
            .layer(axum::middleware::from_fn(
                crate::api::request_context::request_context,
            ))
            .with_state(state);
        tracing::info!(address = %listener.local_addr()?, "websocket server listening");
        let server = tokio::spawn(async move {
            if let Err(error) = axum::serve(listener, router).await {
                tracing::error!(%error, "websocket server stopped");
            }
        });
        Ok(Self { tx, server })
    }

    pub fn broadcast(&self, message: &EventMessage) {
        let _ = self.tx.send(message.clone());
    }
}

impl Drop for CodeServer {
    fn drop(&mut self) {
        self.server.abort();
    }
}

async fn upgrade(
    State(state): State<SubscriptionState>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Response {
    let Some(keys) = state.keys else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let Some(key) = headers
        .get("x-api-key")
        .and_then(|value| value.to_str().ok())
    else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    match keys.lookup_access(key).await {
        Ok(Some(access)) if access.role.allows(Operation::ViewJournal) => {}
        Ok(Some(_)) => return StatusCode::FORBIDDEN.into_response(),
        Ok(None) => return StatusCode::UNAUTHORIZED.into_response(),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
    let key = key.to_owned();
    let messages = state.tx.subscribe();
    ws.max_message_size(1024)
        .on_upgrade(move |session| serve_client(session, messages, keys, key))
        .into_response()
}

async fn serve_client(
    mut socket: WebSocket,
    mut messages: broadcast::Receiver<EventMessage>,
    keys: Arc<ApiKeyService>,
    key: String,
) {
    let mut interval = tokio::time::interval(VALIDATION_INTERVAL);
    loop {
        tokio::select! {
            _ = interval.tick() => {
                if keys.validate(&key, Operation::ViewJournal).await.is_none() {
                    let _ = socket.send(Message::Close(None)).await;
                    break;
                }
            }
            incoming = socket.recv() => {
                if matches!(incoming, None | Some(Err(_)) | Some(Ok(Message::Close(_)))) {
                    break;
                }
            }
            outgoing = messages.recv() => {
                let Ok(message) = outgoing else { break; };
                let Some(access) = keys.access(&key).await else { break; };
                if access.role.allows(Operation::ViewJournal) && message.camera().is_some_and(|id| access.allows_camera(id)) {
                    let Ok(json) = serde_json::to_string(&message) else { continue; };
                    if socket.send(Message::Text(json.into())).await.is_err() {
                        break;
                    }
                }
            }
        }
    }
}
