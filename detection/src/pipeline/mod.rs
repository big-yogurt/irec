use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use tokio::sync::Semaphore;

use crate::data::Frame;
use crate::decoder::AttemptResult;
use crate::preview::Preview;
use crate::repository::{CodeEncoding, Corners, ScanEventState};
use crate::ws::CodeServer;

mod alerts;
mod event;
mod runner;
mod worker;

pub use runner::Pipeline;

struct Shared {
    cameras: Arc<crate::sources::CameraControl>,
    server: CodeServer,
    preview: Preview,
    stats: Arc<Stats>,
    recovery_slots: Arc<Semaphore>,
    localization_alerts: alerts::LocalizationAlerts,
}

struct ProcessingResult {
    timings: crate::sources::Timings,
    score: Option<f32>,
    aligned: Option<Arc<Frame>>,
    fixed: Option<Arc<Frame>>,
    state: ScanEventState,
    corners: Option<Corners>,
    code: Option<String>,
    code_bytes: Option<Vec<u8>>,
    encoding: Option<CodeEncoding>,
    attempts: Vec<AttemptResult>,
    crop: Option<Frame>,
    recovery_request_id: Option<String>,
    recovery_diagnostics: Option<crate::recovery_client::proto::RecoveryDiagnostics>,
    error: Option<String>,
}

impl ProcessingResult {
    fn mark(&self, index: u64, slot: usize) -> crate::sources::Candidate {
        crate::sources::Candidate {
            index,
            slot,
            corners: self.corners,
            confidence: self.score,
            state: self.state,
            code: self.code.clone(),
            encoding: self.encoding,
            timings: self.timings.clone(),
            crop: self.aligned.clone(),
            restored: self.fixed.clone(),
            recovery_diagnostics: self.recovery_diagnostics.clone(),
        }
    }

    fn new(state: ScanEventState) -> Self {
        Self {
            timings: Default::default(),
            score: None,
            aligned: None,
            fixed: None,
            state,
            corners: None,
            code: None,
            code_bytes: None,
            encoding: None,
            attempts: Vec::new(),
            crop: None,
            recovery_request_id: None,
            recovery_diagnostics: None,
            error: None,
        }
    }
}

#[derive(Default)]
pub struct Stats {
    processed: AtomicU64,
    dropped: AtomicU64,
    recovery_pending: AtomicU64,
    total_frame_ms: AtomicU64,
    queue_us: AtomicU64,
    detection_us: AtomicU64,
    recovery_us: AtomicU64,
    decoded: AtomicU64,
    restored: AtomicU64,
    blurry: AtomicU64,
}

impl Stats {
    pub fn snapshot(&self) -> serde_json::Value {
        serde_json::json!({
            "processed_frames": self.processed.load(Ordering::Relaxed),
            "dropped_frames": self.dropped.load(Ordering::Relaxed),
            "decoded_events": self.decoded.load(Ordering::Relaxed),
            "restored_events": self.restored.load(Ordering::Relaxed),
            "blurry_frames": self.blurry.load(Ordering::Relaxed),
            "recovery_pending": self.recovery_pending.load(Ordering::Relaxed),
            "total_queue_us": self.queue_us.load(Ordering::Relaxed),
            "total_detection_us": self.detection_us.load(Ordering::Relaxed),
            "total_recovery_us": self.recovery_us.load(Ordering::Relaxed),
            "total_frame_ms": self.total_frame_ms.load(Ordering::Relaxed),
        })
    }
}

struct PendingRecovery(Arc<Stats>);

impl PendingRecovery {
    fn new(stats: Arc<Stats>) -> Self {
        stats.recovery_pending.fetch_add(1, Ordering::Relaxed);
        Self(stats)
    }
}

impl Drop for PendingRecovery {
    fn drop(&mut self) {
        self.0.recovery_pending.fetch_sub(1, Ordering::Relaxed);
    }
}
