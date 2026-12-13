use super::{CameraControl, Frame, is_reachable};
use crate::repository::{CodeEncoding, Corners, ScanEventState};
use serde::Serialize;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Default, Serialize)]
pub(crate) struct Timings {
    pub prepare_us: u64,
    pub detect_us: u64,
    pub rectify_us: u64,
    pub decode_us: u64,
    pub rpc_us: Option<u64>,
    pub reread_us: Option<u64>,
}

#[derive(Clone, Serialize)]
pub(crate) struct Candidate {
    pub index: u64,
    pub slot: usize,
    pub corners: Option<Corners>,
    pub confidence: Option<f32>,
    pub state: ScanEventState,
    pub code: Option<String>,
    pub encoding: Option<CodeEncoding>,
    pub timings: Timings,
    #[serde(skip)]
    pub crop: Option<Arc<Frame>>,
    #[serde(skip)]
    pub restored: Option<Arc<Frame>>,
    #[serde(skip)]
    pub recovery_diagnostics: Option<crate::recovery_client::proto::RecoveryDiagnostics>,
}

#[derive(Clone)]
pub(crate) struct Snapshot {
    pub image: Arc<Frame>,
    pub index: Option<u64>,
    pub fps: Option<f64>,
    pub marks: Vec<Candidate>,
    pub recovery: Option<Candidate>,
}

#[derive(Default)]
pub(super) struct Monitor {
    requested: Option<Instant>,
    snapshot: Option<Snapshot>,
    previous: Option<Instant>,
}

impl Monitor {
    pub(super) fn observing(&self) -> bool {
        self.requested
            .is_some_and(|at| at.elapsed() < Duration::from_secs(4))
    }
    pub(super) fn expire(&mut self) {
        if !self.observing() {
            *self = Self::default();
        }
    }

    fn complete(&mut self, mark: Candidate) {
        let Some(snapshot) = &mut self.snapshot else {
            return;
        };
        if mark.timings.rpc_us.is_some()
            && snapshot
                .recovery
                .as_ref()
                .is_none_or(|old| old.index <= mark.index)
        {
            snapshot.recovery = Some(mark.clone());
        }
        if snapshot.index == Some(mark.index)
            && let Some(target) = snapshot.marks.get_mut(mark.slot)
        {
            *target = mark;
        }
    }
}

impl CameraControl {
    pub(crate) fn snapshot(&self, id: &str) -> Option<Snapshot> {
        let mut cameras = self.cameras.lock().unwrap();
        let state = cameras.get_mut(id)?;
        if !state.active || !is_reachable(state) {
            return None;
        }
        state.monitor.expire();
        state.monitor.requested = Some(Instant::now());
        if let Some(snapshot) = &state.monitor.snapshot {
            return Some(snapshot.clone());
        }
        Some(Snapshot {
            image: state.image.clone()?,
            index: None,
            fps: None,
            marks: vec![],
            recovery: None,
        })
    }

    pub(crate) fn watching(&self, id: &str) -> bool {
        self.cameras
            .lock()
            .unwrap()
            .get(id)
            .is_some_and(|c| c.active && c.monitor.observing())
    }

    pub(crate) fn show_frame(&self, image: Arc<Frame>, index: u64, marks: Vec<Candidate>) {
        let mut cameras = self.cameras.lock().unwrap();
        let Some(state) = cameras.get_mut(&image.camera_id) else {
            return;
        };
        if !state.active || state.quarantine || !state.monitor.observing() {
            return;
        }
        let monitor = &mut state.monitor;
        let old = monitor.snapshot.take();
        let fps = monitor.previous.replace(Instant::now()).map(|at| {
            let rate = 1.0 / at.elapsed().as_secs_f64().max(0.001);
            old.as_ref()
                .and_then(|s| s.fps)
                .map_or(rate, |prev| 0.75 * prev + 0.25 * rate)
        });
        monitor.snapshot = Some(Snapshot {
            image,
            index: Some(index),
            marks,
            fps,
            recovery: old.and_then(|s| s.recovery),
        });
    }

    pub(crate) fn finish_mark(&self, id: &str, mark: Candidate) {
        if let Some(state) = self.cameras.lock().unwrap().get_mut(id)
            && state.active
            && state.monitor.observing()
        {
            state.monitor.complete(mark);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::PixelFormat;
    #[test]
    fn late_reply_does_not_replace_current_polygon_or_newer_recovery() {
        let control = CameraControl::default();
        let image = Arc::new(Frame {
            camera_id: "test".into(),
            width: 2,
            height: 2,
            format: PixelFormat::Gray8,
            data: vec![0; 4],
            captured_at: std::time::SystemTime::now(),
        });
        control.add_source("test", Duration::from_secs(5), None);
        control.observe(image.clone(), false);
        assert!(!control.watching("test"));
        assert!(control.snapshot("test").is_some());
        let mark = |index| Candidate {
            index,
            slot: 0,
            corners: None,
            confidence: Some(0.9),
            state: ScanEventState::DecodedAfterRecovery,
            code: Some(index.to_string()),
            encoding: Some(CodeEncoding::Utf8),
            timings: Timings {
                rpc_us: Some(50),
                ..Default::default()
            },
            crop: Some(image.clone()),
            restored: Some(image.clone()),
            recovery_diagnostics: None,
        };
        control.show_frame(image.clone(), 3, vec![mark(3)]);
        control.finish_mark("test", mark(2));
        control.finish_mark("test", mark(1));
        let snapshot = control.snapshot("test").unwrap();
        assert_eq!(snapshot.marks[0].index, 3);
        assert_eq!(snapshot.recovery.unwrap().index, 2);
        control.disable("test");
        assert!(control.snapshot("test").is_none());
    }
}
