use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::repository::ScanEventState;

pub(super) struct LocalizationAlerts {
    cameras: Mutex<HashMap<String, Window>>,
    period: Duration,
    limit: usize,
}

#[derive(Default)]
struct Window {
    recent: VecDeque<Instant>,
    notified: Option<Instant>,
}

impl LocalizationAlerts {
    pub(super) fn new(period: Duration, limit: usize) -> Self {
        Self {
            cameras: Mutex::new(HashMap::new()),
            period,
            limit,
        }
    }

    pub(super) fn observe(&self, camera: &str, state: ScanEventState) -> bool {
        if !matches!(
            state,
            ScanEventState::NoCandidate | ScanEventState::InvalidGeometry
        ) {
            return false;
        }
        let now = Instant::now();
        let mut cameras = self.cameras.lock().unwrap();
        let window = cameras.entry(camera.into()).or_default();
        while window
            .recent
            .front()
            .is_some_and(|instant| now.duration_since(*instant) >= self.period)
        {
            window.recent.pop_front();
        }
        if window.recent.len() >= self.limit {
            window.recent.pop_front();
        }
        window.recent.push_back(now);
        if window.recent.len() >= self.limit
            && window
                .notified
                .is_none_or(|instant| now.duration_since(instant) >= self.period)
        {
            window.notified = Some(now);
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_failures_by_camera_and_sends_one_alert_per_window() {
        let alerts = LocalizationAlerts::new(Duration::from_secs(10), 2);
        assert!(!alerts.observe("a", ScanEventState::NoCandidate));
        assert!(!alerts.observe("b", ScanEventState::InvalidGeometry));
        assert!(!alerts.observe("a", ScanEventState::Blurred));
        assert!(alerts.observe("a", ScanEventState::InvalidGeometry));
        assert!(!alerts.observe("a", ScanEventState::NoCandidate));
        assert!(alerts.observe("b", ScanEventState::NoCandidate));
    }
}
