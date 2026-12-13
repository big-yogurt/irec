use std::time::Duration;

use tonic::transport::Channel;
use tonic::{Code, Request, Status};

use crate::config::RestoreConfig;
use crate::data::Frame;
use crate::error::Result;

use super::png_frame;
use super::proto::RecoveryRequest;
use super::proto::irec_client::IrecClient;
use super::transport;

const SEND_MIME: &str = "image/png";
const MAX_RESPONSE: usize = 4 * 1024 * 1024;
const MAX_GRPC_TIMEOUT: Duration = Duration::from_secs(99_999_999 * 3600);

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum RestoreFailure {
    #[error("recovery deadline exceeded")]
    Deadline,
    #[error("recovery service unavailable")]
    Unavailable,
    #[error("invalid recovery response")]
    InvalidResponse,
    #[error("could not encode recovery image")]
    InvalidInput,
    #[error("recovery RPC failed")]
    Rpc,
}

impl RestoreFailure {
    fn from_status(status: &Status) -> Self {
        match status.code() {
            // Tonic can report an expired grpc-timeout as Cancelled.
            Code::DeadlineExceeded | Code::Cancelled => Self::Deadline,
            Code::Unavailable => Self::Unavailable,
            Code::OutOfRange => Self::InvalidResponse,
            _ => Self::Rpc,
        }
    }
}

#[derive(Clone)]
pub struct RestoreClient {
    client: IrecClient<Channel>,
    timeout: Duration,
}

impl RestoreClient {
    pub fn new(cfg: &RestoreConfig) -> Result<Self> {
        let timeout = Duration::from_millis(cfg.timeout_ms);
        let channel = transport::channel(cfg, timeout)?;
        Ok(Self {
            client: IrecClient::new(channel).max_decoding_message_size(MAX_RESPONSE),
            timeout,
        })
    }

    pub async fn fix(
        &self,
        image: &Frame,
        request_id: &str,
        event_id: i64,
    ) -> std::result::Result<
        (
            Frame,
            Option<crate::recovery_client::proto::RecoveryDiagnostics>,
        ),
        RestoreFailure,
    > {
        self.fix_with(image, request_id, event_id, false).await
    }

    pub async fn fix_with(
        &self,
        image: &Frame,
        request_id: &str,
        event_id: i64,
        diagnostics: bool,
    ) -> std::result::Result<
        (
            Frame,
            Option<crate::recovery_client::proto::RecoveryDiagnostics>,
        ),
        RestoreFailure,
    > {
        let mut request = Request::new(RecoveryRequest {
            image: png_frame::encode(image).ok_or(RestoreFailure::InvalidInput)?,
            mime_type: SEND_MIME.into(),
            request_id: request_id.into(),
            event_id,
            timeout_ms: self.timeout.as_millis() as u64,
            diagnostics,
        });
        request.set_timeout(self.timeout.min(MAX_GRPC_TIMEOUT));

        let mut client = self.client.clone();
        let response = tokio::time::timeout(self.timeout, client.recovery_image(request))
            .await
            .map_err(|_| RestoreFailure::Deadline)?
            .map_err(|status| {
                tracing::warn!(%request_id, code = ?status.code(), "recovery request failed");
                RestoreFailure::from_status(&status)
            })?
            .into_inner();

        if response.request_id != request_id || response.mime_type != SEND_MIME {
            tracing::warn!(%request_id, "invalid recovery response metadata");
            return Err(RestoreFailure::InvalidResponse);
        }

        let frame = png_frame::decode(&response.image, &image.camera_id, image.captured_at)
            .ok_or_else(|| {
                tracing::warn!(%request_id, "invalid recovery response image");
                RestoreFailure::InvalidResponse
            })?;
        let diagnostics = response.diagnostics.filter(|trace| {
            !trace.input_png.is_empty()
                || !trace.mask_png.is_empty()
                || !trace.output_png.is_empty()
        });
        Ok((frame, diagnostics))
    }
}
