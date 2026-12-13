use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
pub struct Calibration {
    /// Source coordinates in pixels, ordered as left, top, width, height.
    pub zone: [u32; 4],
    pub exposure_confirmed: bool,
    pub position_confirmed: bool,
}

impl Calibration {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        let [left, top, width, height] = self.zone.map(|value| value as f32);
        x >= left && y >= top && x < left + width && y < top + height
    }
}
