use crate::config::CameraConfig;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

type Modes = BTreeMap<String, BTreeSet<u16>>;

fn parse(output: &str) -> Modes {
    let mut modes = Modes::new();
    let mut size = None;
    for line in output.lines().map(str::trim) {
        if line.starts_with('[') || line.starts_with("Size:") {
            size = line.strip_prefix("Size: Discrete ").filter(|s| {
                CameraConfig::from_address("probe", "usb", &format!("/dev/video0?size={s}"))
                    .is_some()
            });
            if let Some(s) = size {
                modes.entry(s.into()).or_default();
            }
        } else if let Some(s) = size
            && line.starts_with("Interval: Discrete ")
            && let Some((_, rate)) = line.split_once('(')
            && let Some(value) = rate.strip_suffix(" fps)")
            && let Ok(fps) = value.parse::<f64>()
            && fps.fract() == 0.
            && (1.0..=120.0).contains(&fps)
        {
            modes.entry(s.into()).or_default().insert(fps as u16);
        }
    }
    modes
}

// Probe only nodes enumerated on the server. Missing tools and busy cameras fall back to auto.
pub async fn usb_modes(nodes: &[String]) -> BTreeMap<String, Modes> {
    let mut result = BTreeMap::new();
    let mut probes = tokio::task::JoinSet::new();
    for node in nodes.iter().take(16) {
        let path = node.clone();
        probes.spawn(async move {
            let mut probe = tokio::process::Command::new("v4l2-ctl");
            probe
                .env("LC_ALL", "C")
                .args(["--device", &path, "--list-formats-ext"])
                .kill_on_drop(true);
            let output = tokio::time::timeout(Duration::from_secs(2), probe.output())
                .await
                .ok()?
                .ok()?;
            output
                .status
                .success()
                .then(|| (path, parse(&String::from_utf8_lossy(&output.stdout))))
        });
    }
    while let Some(item) = probes.join_next().await {
        if let Ok(Some((path, modes))) = item {
            result.insert(path, modes);
        }
    }
    result
}

#[test]
fn usb_lists_only_supported_discrete_combinations() {
    let modes = parse(
        "Size: Discrete 640x480\n Interval: Discrete 0.033s (30.000 fps)\n Size: Discrete 1280x720\n Interval: Discrete 0.040s (25.000 fps)\n Size: Stepwise 320x240 - 1920x1080\n Interval: Discrete 0.050s (20.000 fps)",
    );
    assert_eq!(modes["640x480"], BTreeSet::from([30]));
    assert_eq!(modes["1280x720"], BTreeSet::from([25]));
    assert_eq!(modes.len(), 2);
}
