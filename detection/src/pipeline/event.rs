use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Instant, SystemTime};

use crate::data::Frame;
use crate::decoder::Reader;
use crate::geometry::Cropper;
use crate::recovery_client::{RestoreClient, RestoreFailure};
use crate::repository::{Repository, ScanEvent, ScanEventState};
use crate::ws::EventMessage;

use super::{ProcessingResult, Shared};

pub(super) struct EventContext {
    pub(super) monitor_slot: Option<usize>,
    pub(super) repository: Option<Arc<Repository>>,
    pub(super) shared: Arc<Shared>,
    pub(super) reader: Arc<Reader>,
    pub(super) camera_id: String,
    pub(super) camera_kind: &'static str,
    pub(super) frame_index: i64,
    pub(super) captured_at: SystemTime,
    pub(super) model_version: Option<i32>,
    pub(super) settings_version: i32,
    pub(super) event_id: i64,
    pub(super) start: Instant,
    pub(super) diagnostic_frame: Arc<Frame>,
}

impl EventContext {
    pub(super) async fn recover(
        self,
        mut result: ProcessingResult,
        crop: Frame,
        restore: RestoreClient,
    ) {
        let request_id = uuid::Uuid::new_v4().to_string();
        result.recovery_request_id = Some(request_id.clone());
        if let Some(repo) = &self.repository {
            let mut pending = self.event(&result);
            pending.state = ScanEventState::RecoveryPending;
            let _ = repo
                .record_recovery_pending(pending, &self.camera_id, self.camera_kind)
                .await;
        }
        let rpc_start = std::time::Instant::now();
        let reply = restore
            .fix_with(&crop, &request_id, self.event_id, true)
            .await;
        self.shared
            .stats
            .recovery_us
            .fetch_add(rpc_start.elapsed().as_micros() as u64, Ordering::Relaxed);
        self.shared
            .cameras
            .set_recovery_failed(&self.camera_id, reply.is_err());
        result.timings.rpc_us = Some(rpc_start.elapsed().as_micros() as u64);
        match reply {
            Ok((fixed, diagnostics)) => {
                self.shared.preview.show_restored(&fixed);
                let reread = Instant::now();
                let framed = Cropper::new().quiet_zone(&fixed);
                let outcome = tokio::task::block_in_place(|| self.reader.read_roi(&framed));
                result.timings.reread_us = Some(reread.elapsed().as_micros() as u64);
                result.recovery_diagnostics = diagnostics;
                if self.monitor_slot.is_some() {
                    if result.aligned.is_none() {
                        result.aligned = Some(Arc::new(crop));
                    }
                    result.fixed = Some(Arc::new(fixed));
                }
                result
                    .attempts
                    .extend(outcome.attempts.into_iter().map(|mut attempt| {
                        attempt.transform = format!("recovered_{}", attempt.transform);
                        attempt
                    }));
                if outcome.text.is_some() {
                    result.state = ScanEventState::DecodedAfterRecovery;
                    result.code = outcome.text;
                    result.code_bytes = outcome.bytes;
                    result.encoding = outcome.encoding;
                    self.shared.stats.restored.fetch_add(1, Ordering::Relaxed);
                }
            }
            Err(error) => {
                result.state = match error {
                    RestoreFailure::Deadline | RestoreFailure::Unavailable => {
                        ScanEventState::RecoveryTimeout
                    }
                    _ => ScanEventState::Error,
                };
                result.error = Some(error.to_string());
            }
        }
        self.finish(result).await;
    }

    fn event(&self, result: &ProcessingResult) -> ScanEvent {
        let mut event = ScanEvent {
            id: Some(self.event_id),
            camera_id: 0,
            camera_external_id: Some(self.camera_id.clone()),
            frame_index: self.frame_index,
            captured_at: self
                .captured_at
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_millis() as i64)
                .unwrap_or(0),
            state: result.state,
            corners: result.corners,
            code: result.code.clone(),
            code_encoding: result.encoding,
            code_bytes: result.code_bytes.clone(),
            code_hex: None,
            code_length: None,
            model_version: self.model_version,
            settings_version: Some(self.settings_version),
            recovery_request_id: result.recovery_request_id.clone(),
            duration_ms: Some(self.start.elapsed().as_millis().min(i32::MAX as u128) as i32),
            image_path: None,
            error_message: result.error.clone(),
        };
        event.fill_payload_view();
        event
    }

    pub(super) async fn finish(self, result: ProcessingResult) {
        if let Some(slot) = self.monitor_slot {
            self.shared
                .cameras
                .finish_mark(&self.camera_id, result.mark(self.frame_index as u64, slot));
        }
        let mut event = self.event(&result);

        if let Some(repo) = &self.repository {
            let attempts = self.reader.to_db_attempts(&result.attempts, self.event_id);
            let storage = repo.diagnostics();
            let diagnostic = if event.code.is_none() || storage.save_successful() {
                let frame = self.diagnostic_frame.clone();
                let id = self.event_id;
                match tokio::task::spawn_blocking(move || storage.write(id, &frame)).await {
                    Ok(Ok(record)) => record,
                    Ok(Err(error)) => {
                        tracing::warn!(%error, event_id = id, "diagnostic write failed");
                        None
                    }
                    Err(error) => {
                        tracing::warn!(%error, event_id = id, "diagnostic task failed");
                        None
                    }
                }
            } else {
                None
            };
            event.image_path = diagnostic.as_ref().map(|file| file.path.clone());
            if let Err(error) = repo
                .record_processing_with_diagnostic(
                    &mut event,
                    Some((&self.camera_id, self.camera_kind)),
                    attempts,
                    diagnostic,
                )
                .await
            {
                tracing::warn!(%error, state = event.state.as_str(), "event record failed");
                return;
            }
        }
        if event.code.is_some() {
            self.shared.stats.decoded.fetch_add(1, Ordering::Relaxed);
        }
        let alert = self
            .shared
            .localization_alerts
            .observe(&self.camera_id, event.state);
        self.shared
            .server
            .broadcast(&EventMessage::new(event, alert));
    }
}
