//! Offline evaluation of one annotated Data Matrix per frame. No camera, API or database.
use std::io::{BufRead, stdin};
use std::time::{Instant, SystemTime};

use rdm_vision::config::{DetectConfig, NormConfig, RecognitionConfig, RectificationConfig};
use rdm_vision::config::{RecoveryTls, RestoreConfig};
use rdm_vision::data::{Frame, PixelFormat, Point, Region};
use rdm_vision::decoder::Reader;
use rdm_vision::detector::Detector;
use rdm_vision::geometry::{
    ContourCheck, CropResult, Cropper, check_contour, order_corners, quad_iou,
};
use rdm_vision::preprocess::Prepare;
use rdm_vision::recovery_client::RestoreClient;
use serde::Deserialize;

#[derive(Deserialize)]
struct Sample {
    path: String,
    corners: [[f32; 2]; 4],
    text: String,
    export_prefix: Option<String>,
}

fn distance(a: Point, b: Point) -> f32 {
    (a.x - b.x).hypot(a.y - b.y)
}

fn corner_error(reference: [Point; 4], predicted: [Point; 4]) -> f32 {
    let [a, b, c, d] = reference;
    let diagonal = distance(a, c).max(distance(b, d));
    order_corners(reference)
        .into_iter()
        .zip(order_corners(predicted))
        .map(|(x, y)| distance(x, y))
        .sum::<f32>()
        / (4.0 * diagonal)
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let model_path = args
        .next()
        .ok_or_else(|| anyhow::anyhow!("expected ONNX path"))?;
    let input_size = args.next().unwrap_or_else(|| "160".into()).parse()?;
    let confidence: f32 = args.next().unwrap_or_else(|| "0.30".into()).parse()?;
    anyhow::ensure!((32..=2048).contains(&input_size) && (0.0..=1.0).contains(&confidence));
    let mut detector = Detector::new(DetectConfig {
        model_path,
        input_size,
        rotate_input: args.next().unwrap_or_else(|| "false".into()).parse()?,
        ..Default::default()
    })?;
    let refine: bool = args.next().unwrap_or_else(|| "false".into()).parse()?;
    let target_size = args.next().unwrap_or_else(|| "0".into()).parse()?;
    let side = args.next().unwrap_or_else(|| "128".into()).parse()?;
    anyhow::ensure!((32..=1024).contains(&side));
    let prep = Prepare::new(&NormConfig {
        enabled: target_size > 0,
        target_size,
        contrast: 1.0,
        ..Default::default()
    });
    let mut args = args.peekable();
    let require_edges = args.next_if(|arg| arg == "--require-three-edges").is_some();
    anyhow::ensure!(
        !require_edges || refine,
        "edge filtering requires refinement"
    );
    let recovery = if let Some(endpoint) = args.next() {
        let ca_file = args
            .next()
            .ok_or_else(|| anyhow::anyhow!("expected CA path"))?
            .into();
        Some(RestoreClient::new(&RestoreConfig {
            enabled: true,
            endpoint,
            timeout_ms: 3000,
            tls: Some(RecoveryTls {
                ca_file,
                client_identity: None,
            }),
            ..Default::default()
        })?)
    } else {
        None
    };
    let reader = Reader::new(&RecognitionConfig::default(), 500);
    let cropper = Cropper::with_profile(&RectificationConfig {
        width: side,
        height: side,
    });
    for line in stdin().lock().lines() {
        let sample: Sample = serde_json::from_str(&line?)?;
        let image = image::open(sample.path)?.into_luma8();
        let frame = Frame {
            width: image.width(),
            height: image.height(),
            format: PixelFormat::Gray8,
            data: image.into_raw(),
            captured_at: SystemTime::now(),
            camera_id: "offline".into(),
        };
        let reference = sample.corners.map(|[x, y]| Point { x, y });
        let read = |region: &Region, original: Option<&Region>| match cropper
            .crop_homography(&frame, region)
        {
            CropResult::Ok(crop) => (
                reader
                    .read_with_fallback(&crop, &cropper, &frame, region, original)
                    .text,
                Some(crop),
            ),
            _ => (None, None),
        };
        let start = Instant::now();
        let input = prep.run(&frame);
        let mut regions = detector.find(&input, confidence)?;
        Prepare::restore_coordinates(&mut regions, &input, &frame);
        let mut results = Vec::new();
        let mut rejected = Vec::new();
        for region in &mut regions {
            let refinement = if refine {
                rdm_vision::geometry::refine_region(&frame, region)
            } else {
                None
            };
            if require_edges && !rdm_vision::geometry::retain_supported(&frame, region) {
                rejected.push(quad_iou(&reference, &region.corners));
                continue;
            }
            let valid = check_contour(&region.corners, frame.width as f32, frame.height as f32)
                == ContourCheck::Valid;
            let (code, crop) = if valid {
                read(region, refinement.as_ref().map(|fit| &fit.original))
            } else {
                (None, None)
            };
            let invalid_geometry = crop.is_none();
            let crop = match (refinement, crop) {
                (Some(fit), Some(raw)) if code.is_none() => {
                    Some(fit.recovery_crop(&frame, &cropper, raw))
                }
                (_, crop) => crop,
            };
            if let (Some(prefix), Some(raw), None) = (&sample.export_prefix, &crop, &code) {
                image::save_buffer(
                    format!("{prefix}-{}.png", results.len()),
                    &raw.data,
                    raw.width,
                    raw.height,
                    image::ColorType::L8,
                )?;
            }
            let restored = match (&recovery, crop, &code) {
                (Some(client), Some(crop), None) => {
                    let request = uuid::Uuid::new_v4().to_string();
                    let (fixed, _) = client.fix(&crop, &request, 0).await?;
                    Some(reader.read_roi(&cropper.quiet_zone(&fixed)).text)
                }
                _ => None,
            };
            let retry = restored.as_ref().and_then(|value| value.as_deref());
            results.push(serde_json::json!({
                "invalid_geometry":invalid_geometry,
                "iou":quad_iou(&reference, &region.corners),
                "corner_error":corner_error(reference,region.corners),
                "exact":code.as_deref()==Some(&sample.text),
                "wrong":code.as_ref().is_some_and(|text|text!=&sample.text),
                "retried":restored.is_some(),
                "recovered":retry==Some(sample.text.as_str()),
                "wrong_recovery":retry.is_some_and(|text|text!=sample.text),
                "observed":code.as_deref().or(retry).filter(|text|*text!=sample.text)
            }));
        }
        let elapsed = start.elapsed().as_secs_f64() * 1000.0;
        let (oracle, _) = read(
            &Region {
                corners: reference,
                score: 1.0,
            },
            None,
        );
        println!(
            "{}",
            serde_json::json!({"regions":results,"rejected_iou":rejected, "ms":elapsed,
            "reference_exact":oracle.as_deref()==Some(&sample.text)})
        );
    }
    Ok(())
}
