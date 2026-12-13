use serde::{Deserialize, Serialize};

use super::defaults;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NormConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub target_size: u32,
    pub grayscale: bool,
    pub contrast: f32,
}

impl Default for NormConfig {
    fn default() -> Self {
        Self {
            enabled: defaults::NORM_ENABLED,
            target_size: defaults::NORM_TARGET_SIZE,
            grayscale: true,
            contrast: defaults::NORM_CONTRAST,
        }
    }
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectConfig {
    pub model_path: String,
    #[serde(default)]
    pub bootstrap_sha256: Option<String>,
    #[serde(default)]
    pub control_image: Option<String>,
    #[serde(default = "default_input_size")]
    pub input_size: u32,
    pub confidence_threshold: f32,
    pub nms_threshold: f32,
    #[serde(default)]
    pub rotate_input: bool,
    #[serde(default)]
    pub refine_edges: bool,
    #[serde(default)]
    pub require_three_edges: bool,
    #[serde(default = "default_blur_threshold")]
    pub blur_threshold: f32,
}

fn default_input_size() -> u32 {
    defaults::DETECT_INPUT_SIZE
}

fn default_blur_threshold() -> f32 {
    defaults::DETECT_BLUR_THRESHOLD
}

impl Default for DetectConfig {
    fn default() -> Self {
        Self {
            model_path: defaults::DETECT_MODEL_PATH.into(),
            bootstrap_sha256: None,
            control_image: None,
            input_size: default_input_size(),
            confidence_threshold: defaults::DETECT_CONFIDENCE,
            nms_threshold: defaults::DETECT_NMS,
            rotate_input: false,
            refine_edges: false,
            require_three_edges: false,
            blur_threshold: default_blur_threshold(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecognitionConfig {
    #[serde(default = "default_try_harder")]
    pub try_harder: bool,
    #[serde(default = "default_try_rotate")]
    pub try_rotate: bool,
    #[serde(default = "default_try_invert")]
    pub try_invert: bool,
    #[serde(default = "default_try_downscale")]
    pub try_downscale: bool,
    /// Общий предел времени попыток одного кандидата, мс.
    #[serde(default = "default_attempt_budget_ms")]
    pub attempt_budget_ms: u64,
}

fn default_attempt_budget_ms() -> u64 {
    500
}

fn default_try_harder() -> bool {
    defaults::RECOGNITION_TRY_HARDER
}

fn default_try_rotate() -> bool {
    defaults::RECOGNITION_TRY_ROTATE
}

fn default_try_invert() -> bool {
    defaults::RECOGNITION_TRY_INVERT
}

fn default_try_downscale() -> bool {
    defaults::RECOGNITION_TRY_DOWNSCALE
}

impl Default for RecognitionConfig {
    fn default() -> Self {
        Self {
            try_harder: default_try_harder(),
            try_rotate: default_try_rotate(),
            try_invert: default_try_invert(),
            try_downscale: default_try_downscale(),
            attempt_budget_ms: default_attempt_budget_ms(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RectificationConfig {
    pub width: u32,
    pub height: u32,
}

impl Default for RectificationConfig {
    fn default() -> Self {
        Self {
            width: 128,
            height: 128,
        }
    }
}
