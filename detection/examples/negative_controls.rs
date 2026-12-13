//! Send known empty crops through the actual recovery RPC and both reader passes.
use std::collections::HashSet;
use std::path::Path;
use std::time::SystemTime;

use anyhow::{Context, ensure};
use image::GrayImage;
use rdm_vision::config::{RecognitionConfig, RecoveryTls, RestoreConfig};
use rdm_vision::data::{Frame, PixelFormat};
use rdm_vision::decoder::Reader;
use rdm_vision::geometry::Cropper;
use rdm_vision::recovery_client::RestoreClient;
use sha2::{Digest, Sha256};

const COUNT: usize = 20;

fn generated(index: usize) -> GrayImage {
    let k = (index % 4) as u32;
    let mut noise = 17 + k;
    GrayImage::from_fn(160, 160, |x, y| {
        let pitch = 5 + 3 * k;
        noise = noise.wrapping_mul(1664525).wrapping_add(1013904223);
        let value = match index / 4 {
            0 => 85 * k,
            1 => (x * (k + 1) + y * (4 - k)) * 255 / (159 * 5),
            2 => {
                if ((x + k * y) / pitch).is_multiple_of(2) {
                    32
                } else {
                    224
                }
            }
            3 => {
                if (x / pitch + y / pitch).is_multiple_of(2) {
                    0
                } else {
                    255
                }
            }
            _ => noise >> (24 + k),
        };
        image::Luma([value as u8])
    })
}

fn load(directory: Option<&Path>, index: usize) -> anyhow::Result<GrayImage> {
    let Some(dir) = directory else {
        return Ok(generated(index));
    };
    let path = dir.join(format!("{index:02}.png"));
    let image = image::open(&path)
        .with_context(|| path.display().to_string())?
        .into_luma8();
    ensure!(
        image.dimensions() == (160, 160),
        "expected 160x160 for {}",
        path.display()
    );
    Ok(image)
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let endpoint = args.next().context("expected HTTPS endpoint")?;
    ensure!(endpoint.starts_with("https://"), "HTTPS required");
    let ca_file = args.next().context("expected CA certificate")?.into();
    let directory = args.next();
    ensure!(args.next().is_none(), "unexpected arguments");
    let mut hashes = HashSet::new();
    let mut inputs = Vec::new();
    for index in 0..COUNT {
        let gray = load(directory.as_deref().map(Path::new), index)?;
        let digest: String = Sha256::digest(gray.as_raw())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        ensure!(
            hashes.insert(digest.clone()),
            "duplicate control at index {index}"
        );
        inputs.push((
            digest,
            Frame {
                width: gray.width(),
                height: gray.height(),
                format: PixelFormat::Gray8,
                data: gray.into_raw(),
                captured_at: SystemTime::now(),
                camera_id: "negative-control".into(),
            },
        ));
    }
    let client = RestoreClient::new(&RestoreConfig {
        enabled: true,
        endpoint,
        timeout_ms: 3000,
        tls: Some(RecoveryTls {
            ca_file,
            client_identity: None,
        }),
        ..Default::default()
    })?;
    let reader = Reader::new(&RecognitionConfig::default(), 500);
    let cropper = Cropper::new();
    let mut failures = 0;
    for (index, (digest, frame)) in inputs.into_iter().enumerate() {
        let id = uuid::Uuid::new_v4().to_string();
        let before = reader.read_rectified(&frame, &cropper);
        let (fixed, _) = client.fix(&frame, &id, 0).await?;
        let after = reader.read_roi(&cropper.quiet_zone(&fixed));
        let detected = before.text.is_some() || after.text.is_some();
        let incomplete = before.attempts.is_empty() || after.attempts.is_empty();
        failures += usize::from(detected || incomplete);
        println!(
            "{}",
            serde_json::json!({"index":index,"generated":directory.is_none(),
            "gray_sha256":digest,"request_id":id,"read_before":before.text.is_some(),
            "read_after":after.text.is_some(),"incomplete":incomplete})
        );
    }
    ensure!(failures == 0, "{failures} controls failed");
    Ok(())
}
