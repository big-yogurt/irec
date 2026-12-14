//! Local camera probe. Read packed Gray8 frames and return one JSON line per frame.
use std::io::{BufRead, Read, Write};
use std::time::SystemTime;

use anyhow::{Context, ensure};
use rdm_vision::config::{DetectConfig, RecognitionConfig, RectificationConfig};
use rdm_vision::data::{Frame, PixelFormat};
use rdm_vision::decoder::Reader;
use rdm_vision::detector::Detector;
use rdm_vision::geometry::{ContourCheck, CropResult, Cropper, check_contour, refine_region};
use serde_json::json;

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let mut detector = Detector::new(DetectConfig {
        model_path: args.next().context("missing model")?,
        input_size: 256,
        rotate_input: true,
        ..Default::default()
    })?;
    let confidence: f32 = args.next().context("missing confidence")?.parse()?;
    ensure!((0.0..=1.0).contains(&confidence), "invalid confidence");
    let reader = Reader::new(&RecognitionConfig::default(), 500);
    let cropper = Cropper::with_profile(&RectificationConfig {
        width: 128,
        height: 128,
    });
    let mut input = std::io::stdin().lock();
    let mut output = std::io::stdout().lock();
    while !input.fill_buf()?.is_empty() {
        let mut size = [0; 8];
        input.read_exact(&mut size)?;
        let width = u32::from_le_bytes(size[..4].try_into()?);
        let height = u32::from_le_bytes(size[4..].try_into()?);
        ensure!(
            (1..=4096).contains(&width) && (1..=4096).contains(&height),
            "bad frame dimensions"
        );
        let mut data = vec![0; (width * height) as usize];
        input.read_exact(&mut data)?;
        let frame = Frame {
            width,
            height,
            data,
            camera_id: "usb".into(),
            captured_at: SystemTime::now(),
            format: PixelFormat::Gray8,
        };
        let mut results = Vec::new();
        for mut region in detector.find(&frame, confidence)? {
            let fit = refine_region(&frame, &mut region);
            if check_contour(&region.corners, width as f32, height as f32) != ContourCheck::Valid {
                continue;
            }
            let CropResult::Ok(crop) = cropper.crop_homography(&frame, &region) else {
                continue;
            };
            let result = reader.read_with_fallback(
                &crop,
                &cropper,
                &frame,
                &region,
                fit.as_ref().map(|f| &f.original),
            );
            results.push(json!({"corners": region.corners.map(|p| [p.x,p.y]), "score":region.score, "read":result.text.is_some()}));
        }
        writeln!(output, "{}", serde_json::to_string(&results)?)?;
        output.flush()?;
    }
    Ok(())
}
