use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Instant;

use tokio::task::JoinSet;

use crate::config::{Calibration, Settings, Thresholds};
use crate::data::Frame;
use crate::decoder::Reader;
use crate::detector::ModelRuntime;
use crate::error::Result;
use crate::geometry::Cropper;
use crate::preprocess::Prepare;
use crate::recovery_client::RestoreClient;
use crate::repository::{Repository, ScanEventState};
use crate::sources::{CamPace, CameraControl, FrameReceiver};

use super::event::EventContext;
use super::{PendingRecovery, Shared};

mod processing;

pub(super) struct Worker {
    prep: Prepare,
    refine_edges: bool,
    require_three_edges: bool,
    decode_prep: Prepare,
    models: Arc<ModelRuntime>,
    cropper: Cropper,
    reader: Arc<Reader>,
    restore: Option<RestoreClient>,
    thresholds: Arc<std::sync::Mutex<Thresholds>>,
    pace: Arc<CamPace>,
    shared: Arc<Shared>,
    repository: Option<Arc<Repository>>,
    /// Счётчик кадров на камеру (для frame_index).
    frame_counter: u64,
    camera_kind: &'static str,
}

impl Worker {
    pub(super) fn new(
        settings: &Settings,
        shared: Arc<Shared>,
        pace: Arc<CamPace>,
        repository: Option<Arc<Repository>>,
        models: Arc<ModelRuntime>,
        camera_kind: &'static str,
        thresholds: Arc<std::sync::Mutex<Thresholds>>,
    ) -> Result<Self> {
        let restore = if settings.restore_service.enabled {
            Some(RestoreClient::new(&settings.restore_service)?)
        } else {
            None
        };

        Ok(Self {
            refine_edges: settings.detection.refine_edges,
            require_three_edges: settings.detection.require_three_edges,
            prep: Prepare::new(&crate::config::NormConfig {
                contrast: 1.0,
                ..settings.normalization.clone()
            }),
            decode_prep: Prepare::new(&crate::config::NormConfig {
                target_size: 0,
                ..settings.normalization.clone()
            }),
            models,
            cropper: Cropper::with_profile(&settings.rectification),
            reader: Arc::new(Reader::new(
                &settings.recognition,
                settings.recognition.attempt_budget_ms,
            )),
            restore,
            thresholds,
            pace,
            shared,
            repository,
            frame_counter: 0,
            camera_kind,
        })
    }

    // Берём самый свежий кадр слота, промежуточные watch отбрасывает сам
    pub(super) async fn run(
        mut self,
        mut rx: FrameReceiver,
        control: Arc<CameraControl>,
        camera_id: String,
    ) {
        let mut recoveries = JoinSet::new();
        let mut last_sequence: Option<u64> = None;
        let mut health = tokio::time::interval(std::time::Duration::from_secs(1));
        loop {
            tokio::select! {
                changed = rx.changed() => {
                    if changed.is_err() { break; }
                    let frame = rx.borrow_and_update().clone();
                    if let Some(sample) = frame {
                        if let Some(previous) = last_sequence {
                            self.shared.stats.dropped.fetch_add(
                                sample.sequence.saturating_sub(previous + 1), Ordering::Relaxed,
                            );
                        }
                        last_sequence = Some(sample.sequence);
                        let frame = sample.frame;
                        if let Some(calibration) = control.observe(frame.clone(), self.pace.is_hot()) {
                            let ready = self.models.version().is_some();
                            control.set_model_ready(&camera_id, ready);
                            if !ready { continue; }
                            self.shared.stats.queue_us.fetch_add(sample.queued_at.elapsed().as_micros() as u64, Ordering::Relaxed);
                            let thresholds = control.thresholds(&camera_id)
                                .unwrap_or_else(|| *self.thresholds.lock().unwrap());
                            self.handle(frame, calibration, thresholds, &mut recoveries).await;
                        }
                    }
                }
                _ = health.tick() => {
                    if let Some(repo) = &self.repository {
                        control.record_health(&camera_id, repo).await;
                    }
                }
                Some(result) = recoveries.join_next(), if !recoveries.is_empty() => {
                    if let Err(error) = result {
                        tracing::error!(%error, "recovery task failed");
                    }
                }
            }
        }
        while recoveries.join_next().await.is_some() {}
    }

    async fn handle(
        &mut self,
        frame: Arc<Frame>,
        calibration: Calibration,
        thresholds: Thresholds,
        recoveries: &mut JoinSet<()>,
    ) {
        let start = Instant::now();
        self.shared.stats.processed.fetch_add(1, Ordering::Relaxed);
        self.frame_counter += 1;

        let watching = self.shared.cameras.watching(&frame.camera_id);
        let (results, model_version) =
            tokio::task::block_in_place(|| self.process(&frame, thresholds, calibration, watching));
        self.shared
            .stats
            .total_frame_ms
            .fetch_add(start.elapsed().as_millis() as u64, Ordering::Relaxed);
        tracing::debug!(camera = %frame.camera_id, duration_ms = start.elapsed().as_millis(), "frame processed");
        if results.iter().any(|result| result.corners.is_some()) {
            self.pace.mark_seen();
        }

        if watching {
            let marks = results
                .iter()
                .enumerate()
                .take(64)
                .map(|(slot, r)| {
                    let mut mark = r.mark(self.frame_counter, slot);
                    if r.crop.is_some() && self.restore.is_some() {
                        mark.state = ScanEventState::RecoveryPending;
                    }
                    mark
                })
                .collect();
            self.shared
                .cameras
                .show_frame(frame.clone(), self.frame_counter, marks);
        }
        for (slot, mut result) in results.into_iter().enumerate() {
            let context = EventContext {
                monitor_slot: (watching && slot < 64).then_some(slot),
                repository: self.repository.clone(),
                shared: self.shared.clone(),
                reader: self.reader.clone(),
                camera_id: frame.camera_id.clone(),
                camera_kind: self.camera_kind,
                frame_index: self.frame_counter as i64,
                captured_at: frame.captured_at,
                model_version,
                settings_version: thresholds.version,
                event_id: Repository::allocate_event_id(),
                start,
                diagnostic_frame: frame.clone(),
            };
            match (result.crop.take(), &self.restore) {
                (Some(crop), Some(restore)) => {
                    let Ok(slot) = self.shared.recovery_slots.clone().try_acquire_owned() else {
                        result.state = ScanEventState::RecoveryTimeout;
                        result.error = Some("recovery capacity reached".into());
                        context.finish(result).await;
                        continue;
                    };
                    let restore = restore.clone();
                    let pending = PendingRecovery::new(self.shared.stats.clone());
                    recoveries.spawn(async move {
                        let (_slot, _pending) = (slot, pending);
                        context.recover(result, crop, restore).await;
                    });
                }
                _ => context.finish(result).await,
            }
        }
    }
}
