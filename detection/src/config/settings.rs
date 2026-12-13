use serde::{Deserialize, Serialize};
use std::path::Path;

use crate::error::Result;

mod defaults {
    pub const RTSP_ID: &str = "cam-rtsp-01";
    pub const RTSP_URL: &str = "rtsp://localhost:8554/";
    pub const RTSP_FPS: f64 = 10.0;
    pub const RTSP_TRANSPORT: &str = "auto";
    pub const RTSP_RECONNECT_MS: u64 = 2000;
    pub const RTSP_READ_TIMEOUT_MS: u64 = 5000;

    pub const GIGE_ID: &str = "cam-gige-01";
    pub const GIGE_ADDRESS: &str = "127.0.0.1";
    pub const GIGE_INTERFACE: &str = "127.0.0.1";

    pub const NORM_ENABLED: bool = true;
    pub const NORM_TARGET_SIZE: u32 = 640;
    pub const NORM_CONTRAST: f32 = 1.4;

    pub const RESTORE_ENABLED: bool = false;

    pub const DETECT_MODEL_PATH: &str = "models/yolo26n-pose.onnx";
    pub const DETECT_INPUT_SIZE: u32 = 640;
    pub const DETECT_CONFIDENCE: f32 = 0.4;
    pub const DETECT_NMS: f32 = 0.45;
    pub const DETECT_BLUR_THRESHOLD: f32 = 15.0;

    pub const RECOGNITION_TRY_HARDER: bool = true;
    pub const RECOGNITION_TRY_ROTATE: bool = true;
    pub const RECOGNITION_TRY_INVERT: bool = true;
    pub const RECOGNITION_TRY_DOWNSCALE: bool = true;

    pub const RESTORE_ENDPOINT: &str = "http://127.0.0.1:50051";
    pub const RESTORE_TIMEOUT_MS: u64 = 2000;

    pub const WS_PORT: u16 = 3001;
    pub const WS_REPEAT_MS: u64 = 3000;

    pub const PIPELINE_COLD_FPS: f64 = 4.0;
    pub const PIPELINE_HOT_FPS: f64 = 30.0;
    pub const PIPELINE_HOT_HOLD_MS: u64 = 2000;

    pub const PREVIEW: bool = false;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    pub cameras: Vec<CameraConfig>,
    pub normalization: NormConfig,
    pub detection: DetectConfig,
    pub recognition: RecognitionConfig,
    pub restore_service: RestoreConfig,
    pub websocket: WebSocketConfig,
    #[serde(default)]
    pub pipeline: PipelineConfig,
    #[serde(default)]
    pub rectification: RectificationConfig,
    #[serde(default)]
    pub diagnostics: crate::config::DiagnosticConfig,
    #[serde(default)]
    pub monitoring: MonitoringConfig,
    #[serde(default)]
    pub database: crate::config::DatabaseConfig,
    #[serde(default)]
    pub api: crate::config::ApiConfig,
    #[serde(default = "default_preview")]
    pub preview: bool,
}

fn default_preview() -> bool {
    defaults::PREVIEW
}

impl Settings {
    // Загрузить настройки
    pub fn load(path: impl AsRef<Path>) -> Result<(Self, bool)> {
        let path = path.as_ref();

        let (mut cfg, created) = match std::fs::read_to_string(path) {
            Ok(text) => (serde_json::from_str::<Settings>(&text)?, false),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let defaults = Settings::default();
                defaults.save(path)?;
                (defaults, true)
            }
            Err(error) => return Err(error.into()),
        };
        if let Ok(url) = std::env::var("DATABASE_URL") {
            cfg.database.url = url;
        }
        if let Ok(data_dir) = std::env::var("DATA_DIR") {
            cfg.database.data_dir = data_dir;
        }
        if let Ok(bind) = std::env::var("API_BIND") {
            cfg.api.bind = bind;
        }
        if let Ok(endpoint) = std::env::var("DETECTION_RECOVERY_ENDPOINT") {
            cfg.restore_service.endpoint = endpoint;
            cfg.restore_service.enabled = true;
        }
        if let Some(ca_file) = std::env::var_os("DETECTION_RECOVERY_CA_FILE") {
            let tls = cfg.restore_service.tls.get_or_insert_with(|| RecoveryTls {
                ca_file: Default::default(),
                client_identity: None,
            });
            tls.ca_file = ca_file.into();
        }
        cfg.restore_service
            .resolve_tls_paths(path.parent().unwrap_or_else(|| Path::new(".")));
        cfg.validate()?;
        Ok((cfg, created))
    }

    fn validate(&self) -> Result<()> {
        use crate::error::AppError;

        let detect = &self.detection;
        if detect.require_three_edges && !detect.refine_edges {
            return Err(AppError::Config(
                "detection.require_three_edges requires detection.refine_edges".into(),
            ));
        }
        if !(32..=2048).contains(&detect.input_size)
            || !(0.0..=1.0).contains(&detect.confidence_threshold)
            || !(0.0..=1.0).contains(&detect.nms_threshold)
            || !detect.blur_threshold.is_finite()
            || detect.blur_threshold < 0.0
        {
            return Err(AppError::Config(
                "invalid detector input size or thresholds".into(),
            ));
        }
        if !(24..=1024).contains(&self.rectification.width)
            || !(24..=1024).contains(&self.rectification.height)
        {
            return Err(AppError::Config(
                "invalid rectification profile size".into(),
            ));
        }
        if !(1..=3650).contains(&self.diagnostics.retention_days) {
            return Err(AppError::Config(
                "invalid diagnostic retention period".into(),
            ));
        }
        if self.monitoring.localization_window_secs == 0
            || !(1..=10_000).contains(&self.monitoring.localization_failure_count)
        {
            return Err(AppError::Config(
                "invalid localization alert profile".into(),
            ));
        }
        let pipeline = &self.pipeline;
        if !(0.01..=240.0).contains(&pipeline.cold_fps)
            || !(pipeline.cold_fps..=240.0).contains(&pipeline.hot_fps)
            || pipeline.hot_hold_ms == 0
        {
            return Err(AppError::Config("invalid camera pacing profile".into()));
        }
        if self.restore_service.enabled
            && (!(1..=128).contains(&self.restore_service.max_concurrent)
                || self.restore_service.timeout_ms == 0)
        {
            return Err(AppError::Config(
                "invalid recovery concurrency or timeout".into(),
            ));
        }
        let mut ids = std::collections::HashSet::new();
        for camera in &self.cameras {
            if camera.id().trim().is_empty() || !ids.insert(camera.id()) {
                return Err(AppError::Config(
                    "camera IDs must be unique and nonempty".into(),
                ));
            }
            if let CameraConfig::Usb(config) = camera
                && !config.valid()
            {
                return Err(crate::error::AppError::Config("invalid USB profile".into()));
            }
            if let CameraConfig::Gige(config) = camera
                && config.enabled
                && (config.read_timeout_ms == 0 || config.reconnect_delay_ms == 0)
            {
                return Err(AppError::Config(format!(
                    "invalid GigE profile for {}",
                    camera.id()
                )));
            }
            if let CameraConfig::Rtsp(config) = camera {
                let valid_url =
                    url::Url::parse(&config.url).is_ok_and(|url| url.scheme() == "rtsp");
                if camera.enabled()
                    && (!valid_url
                        || !(0.01..=240.0).contains(&config.fps)
                        || config.reconnect_delay_ms == 0
                        || config.read_timeout_ms == 0
                        || !matches!(config.transport.as_str(), "auto" | "tcp" | "udp"))
                {
                    return Err(AppError::Config(format!(
                        "invalid RTSP profile for {}",
                        camera.id()
                    )));
                }
            }
        }
        Ok(())
    }

    // Записать настройки в файл в читаемом виде
    fn save(&self, path: &Path) -> Result<()> {
        let text = serde_json::to_string_pretty(self)?;
        std::fs::write(path, text)?;
        Ok(())
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            cameras: vec![
                CameraConfig::Rtsp(RtspConfig::default()),
                CameraConfig::Gige(GigeConfig::default()),
            ],
            normalization: NormConfig::default(),
            detection: DetectConfig::default(),
            recognition: RecognitionConfig::default(),
            restore_service: RestoreConfig::default(),
            websocket: WebSocketConfig::default(),
            pipeline: PipelineConfig::default(),
            rectification: RectificationConfig::default(),
            diagnostics: crate::config::DiagnosticConfig::default(),
            monitoring: MonitoringConfig::default(),
            database: super::db::DatabaseConfig::default(),
            api: super::db::ApiConfig::default(),
            preview: defaults::PREVIEW,
        }
    }
}

mod camera;
mod processing;
mod runtime;

pub use camera::{
    CameraConfig, GigeConfig, RtspConfig, SourcePlan, UsbConfig, plan_source_change, public_address,
};
pub use processing::{DetectConfig, NormConfig, RecognitionConfig, RectificationConfig};
pub use runtime::{
    MonitoringConfig, PipelineConfig, RecoveryIdentity, RecoveryTls, RestoreConfig, WebSocketConfig,
};

#[test]
fn edge_filter_requires_refinement_and_is_opt_in() {
    let mut settings = Settings::default();
    settings.cameras.clear();
    assert!(!settings.detection.require_three_edges);
    settings.detection.require_three_edges = true;
    assert!(
        settings
            .validate()
            .unwrap_err()
            .to_string()
            .contains("refine_edges")
    );
    settings.detection.refine_edges = true;
    settings.validate().unwrap();
}
