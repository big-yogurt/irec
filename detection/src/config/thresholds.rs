use serde::{Deserialize, Serialize};

/// Threshold values and the revision used to process a frame.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, sqlx::FromRow)]
pub struct Thresholds {
    pub confidence: f32,
    pub sharpness: f32,
    pub version: i32,
}
