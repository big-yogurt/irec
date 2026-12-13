use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use serde::Serialize;

use crate::config::{Calibration, Thresholds};
use crate::data::Frame;
use crate::repository::{CameraRecord, Repository};

pub(crate) mod monitor;
struct CameraState {
    monitor: monitor::Monitor,
    active: bool,
    calibration: Option<Calibration>,
    observed: Option<ControlFrame>,
    image: Option<Arc<Frame>>,
    last_health: Option<bool>,
    recovery_failed: bool,
    model_ready: bool,
    read_timeout: Duration,
    hot: bool,
}

#[derive(Clone, Copy, Serialize)]
pub struct ControlFrame {
    pub width: u32,
    pub height: u32,
    pub captured_at: u64,
    #[serde(skip)]
    seen_at: Instant,
}

#[derive(Default)]
pub struct CameraControl {
    cameras: Mutex<HashMap<String, CameraState>>,
    thresholds: Mutex<HashMap<String, Thresholds>>,
}

impl CameraControl {
    pub fn thresholds(&self, id: &str) -> Option<Thresholds> {
        self.thresholds.lock().unwrap().get(id).copied()
    }

    pub fn update_thresholds(&self, id: String, thresholds: Thresholds) {
        let mut overrides = self.thresholds.lock().unwrap();
        if overrides
            .get(&id)
            .is_none_or(|current| current.version <= thresholds.version)
        {
            overrides.insert(id, thresholds);
        }
    }

    pub fn add_source(&self, id: &str, timeout: Duration, saved: Option<&CameraRecord>) {
        let calibration =
            saved.and_then(|camera| serde_json::from_value(camera.calibration.clone()).ok());
        self.cameras.lock().unwrap().insert(
            id.into(),
            CameraState {
                monitor: Default::default(),
                calibration,
                active: saved.is_none_or(|camera| camera.active),
                observed: None,
                image: None,
                last_health: None,
                recovery_failed: false,
                model_ready: true,
                read_timeout: timeout,
                hot: false,
            },
        );
    }

    pub fn observe(&self, frame: Arc<Frame>, hot: bool) -> Option<Calibration> {
        let mut cameras = self.cameras.lock().unwrap();
        let state = cameras.get_mut(&frame.camera_id)?;
        state.monitor.expire();
        if !state.model_ready || state.calibration.is_none() {
            state.monitor = Default::default();
        }
        state.hot = hot;
        state.observed = Some(ControlFrame {
            width: frame.width,
            height: frame.height,
            captured_at: frame
                .captured_at
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64,
            seen_at: Instant::now(),
        });
        state.image = Some(frame);
        state.active.then_some(state.calibration).flatten()
    }

    pub fn validate(&self, id: &str, calibration: Calibration) -> bool {
        let Some(frame) = self.control_frame(id) else {
            return false;
        };
        let [x, y, width, height] = calibration.zone;
        calibration.exposure_confirmed
            && calibration.position_confirmed
            && width > 0
            && height > 0
            && x.checked_add(width)
                .is_some_and(|right| right <= frame.width)
            && y.checked_add(height)
                .is_some_and(|bottom| bottom <= frame.height)
    }

    pub fn calibrate(&self, id: &str, calibration: Calibration) {
        if let Some(state) = self.cameras.lock().unwrap().get_mut(id) {
            state.active = true;
            state.calibration = Some(calibration);
            state.monitor = Default::default();
        }
    }

    pub fn disable(&self, id: &str) {
        if let Some(state) = self.cameras.lock().unwrap().get_mut(id) {
            state.active = false;
            state.monitor = Default::default();
        }
    }

    pub fn control_frame(&self, id: &str) -> Option<ControlFrame> {
        let cameras = self.cameras.lock().unwrap();
        let state = cameras.get(id)?;
        state
            .observed
            .filter(|frame| frame.seen_at.elapsed() <= state.read_timeout)
    }

    pub fn control_image(&self, id: &str) -> Option<Arc<Frame>> {
        let cameras = self.cameras.lock().unwrap();
        let state = cameras.get(id)?;
        if is_reachable(state) {
            state.image.clone()
        } else {
            None
        }
    }

    pub(crate) fn set_model_ready(&self, id: &str, ready: bool) {
        if let Some(state) = self.cameras.lock().unwrap().get_mut(id) {
            state.model_ready = ready;
        }
    }

    pub(crate) fn set_recovery_failed(&self, id: &str, failed: bool) {
        if let Some(state) = self.cameras.lock().unwrap().get_mut(id) {
            state.recovery_failed = failed;
        }
    }

    pub fn mode(&self, id: &str) -> &'static str {
        self.status(id).0
    }

    pub fn status(&self, id: &str) -> (&'static str, Option<&'static str>) {
        let cameras = self.cameras.lock().unwrap();
        let Some(state) = cameras.get(id) else {
            return ("standby", Some("no_source"));
        };
        if !state.active || state.calibration.is_none() {
            ("standby", None)
        } else if !is_reachable(state) {
            ("degraded", Some("no_frame"))
        } else if !state.model_ready {
            ("degraded", Some("no_model"))
        } else if state.recovery_failed {
            ("degraded", Some("recovery_failed"))
        } else if state.hot {
            ("hot", None)
        } else {
            ("cold", None)
        }
    }

    pub async fn record_health(&self, id: &str, repository: &Repository) {
        let reachable = {
            let cameras = self.cameras.lock().unwrap();
            let Some(state) = cameras.get(id) else {
                return;
            };
            let reachable = is_reachable(state);
            if state.last_health == Some(reachable) {
                return;
            }
            reachable
        };
        let reason = (!reachable).then_some("no recent frame");
        if repository
            .record_camera_health_by_external_id(id, reachable, reason)
            .await
            .is_ok()
            && let Some(state) = self.cameras.lock().unwrap().get_mut(id)
        {
            state.last_health = Some(reachable);
        }
    }
}

fn is_reachable(state: &CameraState) -> bool {
    state
        .observed
        .is_some_and(|frame| frame.seen_at.elapsed() <= state.read_timeout)
}
