use std::sync::atomic::Ordering;
use std::time::Instant;

use crate::config::{Calibration, Thresholds};
use crate::data::Frame;
use crate::geometry::{ContourCheck, CropResult, check_contour, order_corners, refine_region};
use crate::preprocess::{Prepare, laplacian_variance};
use crate::repository::{Corners, ScanEventState};

use super::super::ProcessingResult;
use super::Worker;

impl Worker {
    pub(super) fn process(
        &mut self,
        frame: &Frame,
        thresholds: Thresholds,
        calibration: Calibration,
        watching: bool,
    ) -> (Vec<ProcessingResult>, Option<i32>) {
        let expected = (frame.width as usize)
            .checked_mul(frame.height as usize)
            .and_then(|area| area.checked_mul(frame.format.channels()));
        if frame.data.is_empty() || expected != Some(frame.data.len()) {
            return (
                vec![ProcessingResult {
                    error: Some("invalid frame buffer".into()),
                    ..ProcessingResult::new(ScanEventState::Error)
                }],
                None,
            );
        }

        let start = Instant::now();
        let gray = Prepare::grayscale(frame);
        let focus = laplacian_variance(&gray.data, gray.width as usize, gray.height as usize);
        if focus < thresholds.sharpness {
            self.shared.stats.blurry.fetch_add(1, Ordering::Relaxed);
            let mut result = ProcessingResult::new(ScanEventState::Blurred);
            result.timings.prepare_us = start.elapsed().as_micros() as u64;
            return (vec![result], None);
        }

        let detector_input = self.prep.run(&gray);
        let inference = Instant::now();
        let (detection, version) = self.models.find(&detector_input, thresholds.confidence);
        self.shared
            .stats
            .detection_us
            .fetch_add(inference.elapsed().as_micros() as u64, Ordering::Relaxed);
        let mut regions = match detection {
            Ok(regions) => regions,
            Err(error) => {
                tracing::warn!(%error, "detection failed");
                return (
                    vec![ProcessingResult {
                        error: Some("inference failed".into()),
                        ..ProcessingResult::new(ScanEventState::Error)
                    }],
                    version,
                );
            }
        };
        Prepare::restore_coordinates(&mut regions, &detector_input, &gray);
        regions.retain(|region| {
            let x = region.corners.iter().map(|point| point.x).sum::<f32>() / 4.0;
            let y = region.corners.iter().map(|point| point.y).sum::<f32>() / 4.0;
            !x.is_finite() || !y.is_finite() || calibration.contains(x, y)
        });
        let refinements = if self.refine_edges {
            let start = Instant::now();
            let mut refinements = Vec::with_capacity(regions.len());
            regions.retain_mut(|region| {
                let fit = refine_region(&gray, region);
                if self.require_three_edges && !crate::geometry::retain_supported(&gray, region) {
                    return false;
                }
                refinements.push(fit);
                true
            });
            self.shared
                .stats
                .detection_us
                .fetch_add(start.elapsed().as_micros() as u64, Ordering::Relaxed);
            refinements
        } else {
            Vec::new()
        };
        let timings = crate::sources::Timings {
            prepare_us: inference.duration_since(start).as_micros() as u64,
            detect_us: inference.elapsed().as_micros() as u64,
            ..Default::default()
        };
        self.shared.preview.show(&gray, &regions);

        if regions.is_empty() {
            return (
                vec![ProcessingResult {
                    timings,
                    ..ProcessingResult::new(ScanEventState::NoCandidate)
                }],
                version,
            );
        }

        let decoding_frame = self.decode_prep.run(&gray);
        let results = regions
            .into_iter()
            .enumerate()
            .map(|(index, region)| {
                let rectify = Instant::now();
                let check = check_contour(&region.corners, gray.width as f32, gray.height as f32);
                let mut result = ProcessingResult::new(ScanEventState::InvalidGeometry);
                result.score = Some(region.score);
                result.timings = timings.clone();
                let [tl, tr, br, bl] =
                    order_corners(region.corners).map(|point| [point.x, point.y]);
                if check != ContourCheck::NonFinite {
                    result.corners = Some(Corners { tl, tr, br, bl });
                }
                if check != ContourCheck::Valid {
                    result.error = Some(format!("{check:?}"));
                    return result;
                }

                let crop = match self.cropper.crop_homography(&decoding_frame, &region) {
                    CropResult::Ok(crop) => crop,
                    CropResult::Degenerate(error) => {
                        result.error = Some(format!("homography: {error:?}"));
                        return result;
                    }
                };
                result.timings.rectify_us = rectify.elapsed().as_micros() as u64;
                self.shared.preview.show_crop(&crop);
                let refinement = refinements.get(index).and_then(Option::as_ref);
                let decoding = Instant::now();
                let outcome = self.reader.read_with_fallback(
                    &crop,
                    &self.cropper,
                    &decoding_frame,
                    &region,
                    refinement.map(|fit| &fit.original),
                );
                result.timings.decode_us = decoding.elapsed().as_micros() as u64;
                result.attempts = outcome.attempts;
                result.code = outcome.text;
                result.code_bytes = outcome.bytes;
                result.encoding = outcome.encoding;
                if result.code.is_some() {
                    result.state = ScanEventState::Decoded;
                    if watching && index < 8 {
                        result.aligned = Some(std::sync::Arc::new(crop));
                    }
                } else {
                    result.state = ScanEventState::Unreadable;
                    result.crop = Some(match refinement {
                        Some(fit) => fit.recovery_crop(&decoding_frame, &self.cropper, crop),
                        None => crop,
                    });
                    if watching && index < 8 {
                        result.aligned = result.crop.clone().map(std::sync::Arc::new);
                    }
                }
                result
            })
            .collect();
        (results, version)
    }
}
