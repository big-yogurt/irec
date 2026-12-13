use serde::{Deserialize, Serialize};

use super::defaults;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum CameraConfig {
    Rtsp(RtspConfig),
    Gige(GigeConfig),
    Usb(UsbConfig),
    Demo { id: String },
}

impl CameraConfig {
    pub fn id(&self) -> &str {
        match self {
            CameraConfig::Rtsp(c) => &c.id,
            CameraConfig::Gige(c) => &c.id,
            CameraConfig::Usb(c) => &c.id,
            CameraConfig::Demo { id } => id,
        }
    }

    pub fn enabled(&self) -> bool {
        match self {
            CameraConfig::Rtsp(c) => c.enabled,
            CameraConfig::Gige(c) => c.enabled,
            CameraConfig::Usb(c) => c.enabled,
            CameraConfig::Demo { .. } => true,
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
            "usb" => Some(Self::Usb(UsbConfig::parse(id, address)?)),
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
            "demo" => {
                if address != "demo" {
                    return None;
                }
                Some(Self::Demo { id: id.into() })
            }
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsbConfig {
    pub id: String,
    pub device: String,
    pub size: Option<String>,
    pub fps: Option<u16>,
    pub enabled: bool,
}

impl UsbConfig {
    // Only canonical V4L2 nodes are accepted. Never pass a URL or arbitrary path to FFmpeg.
    pub fn valid(&self) -> bool {
        self.device
            .strip_prefix("/dev/video")
            .and_then(|n| n.parse::<u16>().ok())
            .is_some_and(|n| self.device == format!("/dev/video{n}"))
            && matches!(
                self.size.as_deref(),
                None | Some("320x240" | "640x480" | "800x600" | "1280x720" | "1920x1080")
            )
            && self.fps.is_none_or(|f| (1..=120).contains(&f))
    }

    fn parse(id: &str, address: &str) -> Option<Self> {
        let mut parts = address.split('?');
        let mut cfg = Self {
            id: id.into(),
            device: parts.next()?.into(),
            size: None,
            fps: None,
            enabled: true,
        };
        if let Some(query) = parts.next() {
            for pair in query.split('&') {
                match pair.split_once('=')? {
                    ("size", s) if cfg.size.is_none() => cfg.size = Some(s.into()),
                    ("fps", f) if cfg.fps.is_none() => cfg.fps = Some(f.parse().ok()?),
                    _ => return None,
                }
            }
        }
        (parts.next().is_none() && cfg.valid()).then_some(cfg)
    }

    fn canonical_address(&self) -> String {
        let mut query = Vec::new();
        if let Some(size) = &self.size {
            query.push(format!("size={size}"));
        }
        if let Some(fps) = self.fps {
            query.push(format!("fps={fps}"));
        }
        if query.is_empty() {
            self.device.clone()
        } else {
            format!("{}?{}", self.device, query.join("&"))
        }
    }
}

pub struct SourcePlan {
    pub address: String,
    pub process_fps: Option<f64>,
    pub stream_fps: Option<f64>,
    pub calibration_reset: bool,
}

pub fn public_address(kind: &str, address: &str) -> String {
    if kind == "rtsp"
        && let Ok(mut url) = url::Url::parse(address)
    {
        let _ = url.set_username("");
        let _ = url.set_password(None);
        url.set_query(None);
        return url.to_string();
    }
    address
        .chars()
        .filter(|ch| !ch.is_control())
        .take(2048)
        .collect()
}

fn geometry(kind: &str, address: &str) -> Option<String> {
    match CameraConfig::from_address("id", kind, address)? {
        CameraConfig::Usb(cfg) => Some(format!(
            "usb:{}:{}",
            cfg.device,
            cfg.size.unwrap_or_default()
        )),
        CameraConfig::Rtsp(cfg) => Some(format!("rtsp:{}", cfg.url)),
        CameraConfig::Gige(cfg) => Some(format!("gige:{}", cfg.address)),
        CameraConfig::Demo { .. } => Some("demo".into()),
    }
}

/// Собрать новое описание источника. None — параметры не прошли проверку.
pub fn plan_source_change(
    kind: &str,
    current_address: &str,
    current_process: Option<f64>,
    current_stream: Option<f64>,
    address: Option<&str>,
    process_fps: Option<f64>,
    stream_fps: Option<f64>,
) -> Option<SourcePlan> {
    if let Some(fps) = process_fps
        && (!(0.2..=60.0).contains(&fps) || !fps.is_finite())
    {
        return None;
    }
    if let Some(fps) = stream_fps
        && (!(0.2..=120.0).contains(&fps) || !fps.is_finite())
    {
        return None;
    }
    let mut next = address.unwrap_or(current_address).to_owned();
    if let Some(fps) = stream_fps.filter(|_| kind == "usb") {
        let mut cfg = UsbConfig::parse("id", &next)?;
        let rounded = fps.round() as u16;
        if !(1..=120).contains(&rounded) {
            return None;
        }
        cfg.fps = Some(rounded);
        if !cfg.valid() {
            return None;
        }
        next = cfg.canonical_address();
    }
    CameraConfig::from_address("id", kind, &next)?;
    let calibration_reset = geometry(kind, current_address)? != geometry(kind, &next)?;
    let stream_fps = if kind == "usb" {
        UsbConfig::parse("id", &next)
            .and_then(|cfg| cfg.fps.map(f64::from))
            .or(stream_fps)
            .or(current_stream)
    } else {
        stream_fps.or(current_stream)
    };
    Some(SourcePlan {
        address: next,
        process_fps: process_fps.or(current_process),
        stream_fps,
        calibration_reset,
    })
}

#[test]
fn usb_profiles_are_restricted_to_video_nodes() {
    for s in ["/dev/video0", "/dev/video12?size=640x480&fps=30"] {
        assert!(CameraConfig::from_address("test", "usb", s).is_some());
    }
    for s in [
        "0",
        "/dev/video1/../sda",
        "/dev/video0?fps=0",
        "/dev/video0?size=1x1",
        "/dev/video0?fps=25&fps=30",
        "file:///dev/video0",
    ] {
        assert!(CameraConfig::from_address("test", "usb", s).is_none());
    }
}

#[test]
fn fps_change_keeps_usb_geometry_and_hides_nothing_secret() {
    let plan = plan_source_change(
        "usb",
        "/dev/video2?size=640x480&fps=15",
        Some(4.0),
        Some(15.0),
        None,
        Some(2.0),
        Some(10.0),
    )
    .unwrap();
    assert!(!plan.calibration_reset);
    assert_eq!(plan.address, "/dev/video2?size=640x480&fps=10");
    assert_eq!(plan.process_fps, Some(2.0));
    let moved = plan_source_change(
        "usb",
        "/dev/video2?size=640x480",
        None,
        None,
        Some("/dev/video3?size=1280x720"),
        None,
        None,
    )
    .unwrap();
    assert!(moved.calibration_reset);
    assert!(
        plan_source_change(
            "rtsp",
            "rtsp://cam/a",
            None,
            None,
            Some("rtsp://user:secret@cam/a"),
            None,
            None
        )
        .is_none()
    );
}

#[test]
fn demo_fps_change_keeps_source_and_rejects_address() {
    let plan = plan_source_change("demo", "demo", Some(4.0), None, None, Some(2.0), None).unwrap();
    assert!(!plan.calibration_reset);
    assert_eq!(plan.address, "demo");
    assert_eq!(plan.process_fps, Some(2.0));
    assert!(
        plan_source_change(
            "demo",
            "demo",
            None,
            None,
            Some("rtsp://127.0.0.1/live"),
            None,
            None
        )
        .is_none()
    );
}
