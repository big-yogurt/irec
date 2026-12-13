use std::time::Instant;

use super::{ReadOutcome, Reader};
use crate::data::{Frame, Region};
use crate::geometry::{CropResult, Cropper};

impl Reader {
    /// Retry geometry and sampling scale within one candidate budget.
    pub fn read_with_fallback(
        &self,
        crop: &Frame,
        cropper: &Cropper,
        source: &Frame,
        refined: &Region,
        original: Option<&Region>,
    ) -> ReadOutcome {
        let start = Instant::now();
        let mut outcome = self.read_rectified(crop, cropper);
        let (width, height) = cropper.symbol_size();
        // Reproject from the source to avoid smoothing small modules twice.
        let half = (self.cfg.try_harder && self.cfg.try_downscale && width.min(height) >= 128)
            .then(|| {
                Cropper::with_profile(&crate::config::RectificationConfig {
                    width: (width / 2) as u32,
                    height: (height / 2) as u32,
                })
            });
        let retries = [
            original.map(|r| (cropper, r, "unrefined")),
            half.as_ref().map(|c| (c, refined, "half")),
        ];
        for (profile, region, prefix) in retries.into_iter().flatten() {
            if outcome.text.is_some()
                || start.elapsed().as_millis() >= u128::from(self.time_budget_ms)
            {
                break;
            }
            let CropResult::Ok(raw) = profile.crop_homography(source, region) else {
                continue;
            };
            let remaining = self
                .time_budget_ms
                .saturating_sub(start.elapsed().as_millis() as u64);
            let retry = Reader::new(&self.cfg, remaining).read_rectified(&raw, profile);
            outcome
                .attempts
                .extend(retry.attempts.into_iter().map(|mut attempt| {
                    attempt.transform = format!("{prefix}_{}", attempt.transform);
                    attempt
                }));
            outcome.text = retry.text;
            outcome.encoding = retry.encoding;
        }
        outcome
    }
}

#[test]
fn fallback_records_the_successful_outline_and_respects_budget() {
    use crate::config::{RecognitionConfig, RectificationConfig};
    use crate::data::{PixelFormat, Point};
    let img = image::load_from_memory(include_bytes!("../../tests/fixtures/rectified-ecc200.png"))
        .unwrap()
        .into_luma8();
    let source = Frame {
        width: img.width(),
        height: img.height(),
        format: PixelFormat::Gray8,
        data: img.into_raw(),
        camera_id: "fixture".into(),
        captured_at: std::time::UNIX_EPOCH,
    };
    let mut blank = source.clone();
    blank.data.fill(255);
    let region = Region {
        score: 0.9,
        corners: [
            Point { x: 0., y: 0. },
            Point { x: 106., y: 0. },
            Point { x: 106., y: 106. },
            Point { x: 0., y: 106. },
        ],
    };
    let cropper = Cropper::with_profile(&RectificationConfig {
        width: 107,
        height: 107,
    });
    let read = |budget| {
        Reader::new(&RecognitionConfig::default(), budget).read_with_fallback(
            &blank,
            &cropper,
            &source,
            &region,
            Some(&region),
        )
    };
    assert!(read(0).attempts.is_empty());
    let outcome = read(500);
    assert_eq!(outcome.text.as_deref(), Some("DM-0042-000001"));
    assert!(
        outcome
            .attempts
            .last()
            .unwrap()
            .transform
            .starts_with("unrefined_")
    );
}

#[test]
fn reprojection_obeys_downscale_setting_and_budget() {
    use crate::config::{RecognitionConfig, RectificationConfig};
    use crate::data::{PixelFormat, Point};
    let frame = Frame {
        width: 160,
        height: 160,
        format: PixelFormat::Gray8,
        data: vec![255; 160 * 160],
        camera_id: "blank".into(),
        captured_at: std::time::UNIX_EPOCH,
    };
    let region = Region {
        score: 1.0,
        corners: [(16., 16.), (143., 16.), (143., 143.), (16., 143.)].map(|(x, y)| Point { x, y }),
    };
    let cropper = Cropper::with_profile(&RectificationConfig {
        width: 128,
        height: 128,
    });
    let retried = |try_downscale, budget| {
        let config = RecognitionConfig {
            try_downscale,
            try_harder: true,
            ..Default::default()
        };
        Reader::new(&config, budget)
            .read_with_fallback(&frame, &cropper, &frame, &region, None)
            .attempts
            .iter()
            .any(|a| a.transform == "half_original")
    };
    assert!(retried(true, 500));
    assert!(!retried(false, 500));
    assert!(!retried(true, 0));
}
