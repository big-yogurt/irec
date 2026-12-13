use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::defaults;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RestoreConfig {
    #[serde(default = "default_recovery_concurrency")]
    pub max_concurrent: usize,
    #[serde(default = "default_restore_enabled")]
    pub enabled: bool,
    pub endpoint: String,
    pub timeout_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tls: Option<RecoveryTls>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecoveryTls {
    pub ca_file: PathBuf,
    pub client_identity: Option<RecoveryIdentity>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecoveryIdentity {
    pub cert_file: PathBuf,
    pub key_file: PathBuf,
}

impl RestoreConfig {
    pub(super) fn resolve_tls_paths(&mut self, directory: &Path) {
        if let Some(tls) = &mut self.tls {
            tls.ca_file = directory.join(&tls.ca_file);
            if let Some(identity) = &mut tls.client_identity {
                identity.cert_file = directory.join(&identity.cert_file);
                identity.key_file = directory.join(&identity.key_file);
            }
        }
    }
}

fn default_restore_enabled() -> bool {
    defaults::RESTORE_ENABLED
}

fn default_recovery_concurrency() -> usize {
    4
}

impl Default for RestoreConfig {
    fn default() -> Self {
        Self {
            enabled: default_restore_enabled(),
            max_concurrent: default_recovery_concurrency(),
            endpoint: defaults::RESTORE_ENDPOINT.into(),
            timeout_ms: defaults::RESTORE_TIMEOUT_MS,
            tls: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebSocketConfig {
    #[serde(default)]
    pub loopback_only: bool,
    pub port: u16,
    pub repeat_time_ms: u64,
}

impl Default for WebSocketConfig {
    fn default() -> Self {
        Self {
            port: defaults::WS_PORT,
            loopback_only: false,
            repeat_time_ms: defaults::WS_REPEAT_MS,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PipelineConfig {
    #[serde(default = "default_cold_fps")]
    pub cold_fps: f64,
    #[serde(default = "default_hot_fps")]
    pub hot_fps: f64,
    #[serde(default = "default_hot_hold_ms")]
    pub hot_hold_ms: u64,
}

fn default_cold_fps() -> f64 {
    defaults::PIPELINE_COLD_FPS
}

fn default_hot_fps() -> f64 {
    defaults::PIPELINE_HOT_FPS
}

fn default_hot_hold_ms() -> u64 {
    defaults::PIPELINE_HOT_HOLD_MS
}

impl Default for PipelineConfig {
    fn default() -> Self {
        Self {
            cold_fps: default_cold_fps(),
            hot_fps: default_hot_fps(),
            hot_hold_ms: default_hot_hold_ms(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonitoringConfig {
    pub localization_window_secs: u64,
    pub localization_failure_count: usize,
}

impl Default for MonitoringConfig {
    fn default() -> Self {
        Self {
            localization_window_secs: 30,
            localization_failure_count: 10,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::RestoreConfig;

    #[test]
    fn omitted_recovery_flag_uses_the_same_default_as_bootstrap() {
        let config: RestoreConfig =
            serde_json::from_str(r#"{"endpoint":"http://127.0.0.1:50051","timeout_ms":2000}"#)
                .unwrap();
        assert_eq!(config.enabled, RestoreConfig::default().enabled);
        assert!(!config.enabled);
    }
}
