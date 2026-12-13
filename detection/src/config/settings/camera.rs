use serde::{Deserialize, Serialize};

use super::defaults;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum CameraConfig {
    Rtsp(RtspConfig),
    Gige(GigeConfig),
}

impl CameraConfig {
    pub fn id(&self) -> &str {
        match self {
            CameraConfig::Rtsp(c) => &c.id,
            CameraConfig::Gige(c) => &c.id,
        }
    }

    pub fn enabled(&self) -> bool {
        match self {
            CameraConfig::Rtsp(c) => c.enabled,
            CameraConfig::Gige(c) => c.enabled,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RtspConfig {
    pub id: String,
    pub url: String,
    pub fps: f64,
    #[serde(default = "default_transport")]
    pub transport: String,
    pub reconnect_delay_ms: u64,
    pub read_timeout_ms: u64,
    pub enabled: bool,
}

fn default_transport() -> String {
    defaults::RTSP_TRANSPORT.into()
}

impl Default for RtspConfig {
    fn default() -> Self {
        Self {
            id: defaults::RTSP_ID.into(),
            url: defaults::RTSP_URL.into(),
            fps: defaults::RTSP_FPS,
            transport: default_transport(),
            reconnect_delay_ms: defaults::RTSP_RECONNECT_MS,
            read_timeout_ms: defaults::RTSP_READ_TIMEOUT_MS,
            enabled: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GigeConfig {
    pub id: String,
    #[serde(default)]
    pub address: String,
    #[serde(default)]
    pub interface: String,
    #[serde(default = "gige_timeout")]
    pub read_timeout_ms: u64,
    #[serde(default = "gige_retry")]
    pub reconnect_delay_ms: u64,
    pub enabled: bool,
}

fn gige_timeout() -> u64 {
    5000
}
fn gige_retry() -> u64 {
    2000
}

impl Default for GigeConfig {
    fn default() -> Self {
        Self {
            id: defaults::GIGE_ID.into(),
            address: defaults::GIGE_ADDRESS.into(),
            interface: defaults::GIGE_INTERFACE.into(),
            read_timeout_ms: gige_timeout(),
            reconnect_delay_ms: gige_retry(),
            enabled: false,
        }
    }
}

impl CameraConfig {
    /// Addresses registered through the API are backed up with PostgreSQL.
    /// Credentials and signed URLs belong only in protected local configuration.
    pub fn from_address(id: &str, kind: &str, address: &str) -> Option<Self> {
        if address.len() > 2048 || address.chars().any(char::is_control) {
            return None;
        }
        match kind {
            "rtsp" => {
                let url = url::Url::parse(address).ok()?;
                if url.scheme() != "rtsp"
                    || url.host().is_none()
                    || !url.username().is_empty()
                    || url.password().is_some()
                    || url.query().is_some()
                    || url.fragment().is_some()
                {
                    return None;
                }
                Some(Self::Rtsp(RtspConfig {
                    id: id.into(),
                    url: url.into(),
                    ..Default::default()
                }))
            }
            "gige" => {
                let ip: std::net::Ipv4Addr = address.parse().ok()?;
                if ip.is_unspecified() || ip.is_multicast() || ip.is_broadcast() {
                    return None;
                }
                Some(Self::Gige(GigeConfig {
                    id: id.into(),
                    address: ip.to_string(),
                    interface: String::new(),
                    enabled: true,
                    ..Default::default()
                }))
            }
            _ => None,
        }
    }
}
