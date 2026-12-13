use super::{
    ContourCheck, CropResult, Cropper, check_contour, crop::sample_bilinear, order_corners,
};
use crate::data::{Frame, Point, Region};

type Line = (Point, Point);

fn cross(a: Point, b: Point) -> f32 {
    a.x * b.y - a.y * b.x
}
fn delta(a: Point, b: Point) -> Point {
    Point {
        x: b.x - a.x,
        y: b.y - a.y,
    }
}
fn offset(a: Point, d: Point, t: f32) -> Point {
    Point {
        x: a.x + t * d.x,
        y: a.y + t * d.y,
    }
}

fn intersection((a, b): Line, (c, d): Line) -> Option<Point> {
    let u = delta(a, b);
    let v = delta(c, d);
    let denom = cross(u, v);
    if denom.abs() < 1e-4 {
        return None;
    }
    Some(offset(a, u, cross(delta(a, c), v) / denom))
}

// Probe perpendicular to each side. One step is 1/160 of the side,
// so a maximum endpoint displacement of 24 steps allows a 15% correction.
const SAMPLES: usize = 64;
const BAND: usize = 65;
const CENTER: i32 = (BAND / 2) as i32;
const RANGE: i32 = 24;
const TRIM: usize = 4;
const MIN_CONTRAST: f32 = 12.;
const DISPLACEMENT_COST: f32 = 0.30;

fn fit(frame: &Frame, a: Point, b: Point) -> (Line, bool) {
    let edge = delta(a, b);
    let normal = Point {
        x: -edge.y / 160.,
        y: edge.x / 160.,
    };
    let mut scores = [[0f32; BAND]; SAMPLES];
    for (i, column) in scores.iter_mut().enumerate() {
        let base = offset(a, edge, (i as f32 + 0.5) / SAMPLES as f32);
        let mut pixels = [0f32; BAND];
        for (j, pixel) in pixels.iter_mut().enumerate() {
            let p = offset(base, normal, (j as i32 - CENTER) as f32);
            // Extend the nearest real pixel so image boundaries do not look
            // like a dark symbol surrounded by an artificial quiet zone.
            *pixel = sample_bilinear(
                frame,
                p.x.clamp(0., (frame.width - 1) as f32),
                p.y.clamp(0., (frame.height - 1) as f32),
            ) as f32;
        }
        // Reward a light-to-dark transition and penalize texture outside.
        for j in 8..BAND - 8 {
            let outer = (pixels[j - 2] + pixels[j - 4] + pixels[j - 6]) / 3.;
            let inner = (pixels[j + 2] + pixels[j + 4]) / 2.;
            column[j] = (outer - inner) + 0.5 * (pixels[j - 1] - pixels[j + 1])
                - (pixels[j - 2] - pixels[j - 7]).abs() * 0.5;
        }
    }
    let mut best = MIN_CONTRAST;
    let mut line = (a, b);
    for left in -RANGE..=RANGE {
        for right in -RANGE..=RANGE {
            let mut score = 0.;
            for (i, column) in scores.iter().enumerate().take(SAMPLES - TRIM).skip(TRIM) {
                let j = CENTER
                    + left
                    + ((right - left) * (2 * i + 1) as i32 + SAMPLES as i32)
                        .div_euclid(2 * SAMPLES as i32);
                score += column[j as usize];
            }
            score = score / (SAMPLES - 2 * TRIM) as f32
                - DISPLACEMENT_COST * (left.abs() + right.abs()) as f32;
            if score > best {
                best = score;
                line = (
                    offset(a, normal, left as f32),
                    offset(b, normal, right as f32),
                );
            }
        }
    }
    (line, best > MIN_CONTRAST)
}

/// Keep invalid geometry for the event journal. Only filter valid outlines.
pub fn retain_supported(frame: &Frame, region: &Region) -> bool {
    if frame.width == 0
        || frame.height == 0
        || frame.data.len() != frame.expected_len()
        || check_contour(&region.corners, frame.width as f32, frame.height as f32)
            != ContourCheck::Valid
    {
        return true;
    }
    let c = order_corners(region.corners);
    (0..4)
        .filter(|&i| fit(frame, c[i], c[(i + 1) % 4]).1)
        .take(3)
        .count()
        == 3
}

fn refine_corners(frame: &Frame, corners: [Point; 4]) -> Option<[Point; 4]> {
    let valid =
        |c| check_contour(c, frame.width as f32, frame.height as f32) == ContourCheck::Valid;
    if frame.width == 0
        || frame.height == 0
        || frame.data.len() != frame.expected_len()
        || !valid(&corners)
    {
        return None;
    }
    let c = order_corners(corners);
    let lines: [Line; 4] = std::array::from_fn(|i| fit(frame, c[i], c[(i + 1) % 4]).0);
    let mut result = c;
    for i in 0..4 {
        result[i] = intersection(lines[(i + 3) % 4], lines[i])?;
    }
    valid(&result).then_some(result)
}

pub struct Refinement {
    pub original: Region,
    first: Region,
}

impl Refinement {
    /// Preserve the input geometry used to validate the recovery model.
    pub fn recovery_crop(&self, source: &Frame, cropper: &Cropper, fallback: Frame) -> Frame {
        match cropper.crop_homography(source, &self.first) {
            CropResult::Ok(crop) => crop,
            CropResult::Degenerate(_) => fallback,
        }
    }
}

pub fn refine_region(frame: &Frame, region: &mut Region) -> Option<Refinement> {
    let original = *region;
    let first = refine_corners(frame, region.corners)?;
    // Recompute normals from the fitted sides once. Keep the first valid
    // quadrilateral if a new intersection leaves the frame.
    let fitted = refine_corners(frame, first).unwrap_or(first);
    let ordered = order_corners(original.corners);
    if fitted
        .iter()
        .zip(ordered)
        .any(|(a, b)| (a.x - b.x).abs() > 0.01 || (a.y - b.y).abs() > 0.01)
    {
        region.corners = fitted;
        Some(Refinement {
            original,
            first: Region {
                corners: first,
                ..original
            },
        })
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::PixelFormat;

    fn fixture() -> (Frame, Region) {
        let frame = Frame {
            width: 160,
            height: 160,
            data: vec![30; 160 * 160],
            format: PixelFormat::Gray8,
            camera_id: "fixture".into(),
            captured_at: std::time::UNIX_EPOCH,
        };
        let region = Region {
            score: 0.9,
            corners: [
                Point { x: 33., y: 33. },
                Point { x: 133., y: 33. },
                Point { x: 133., y: 133. },
                Point { x: 33., y: 133. },
            ],
        };
        (frame, region)
    }

    #[test]
    fn fits_dark_edges_and_preserves_original_estimate() {
        let (mut frame, mut region) = fixture();
        frame.data.fill(220);
        for y in 30..130 {
            frame.data[y * 160 + 30..y * 160 + 130].fill(30);
        }
        let original = refine_region(&frame, &mut region).unwrap().original;
        assert_eq!(original.corners[0].x, 33.);
        for (fitted, initial) in region.corners.iter().zip(original.corners) {
            assert!((fitted.x - initial.x + 3.5).abs() < 1.0);
            assert!((fitted.y - initial.y + 3.5).abs() < 1.0);
        }
    }

    #[test]
    fn second_pass_corrects_a_skewed_outline_without_losing_detector_corners() {
        let (mut frame, mut region) = fixture();
        frame.data.fill(220);
        for y in 30..130 {
            frame.data[y * 160 + 30..y * 160 + 130].fill(30);
        }
        region.corners[0] = Point { x: 45., y: 40. };
        let first = refine_corners(&frame, region.corners).unwrap();
        let fit = refine_region(&frame, &mut region).unwrap();
        let original = fit.original;
        let cropper = Cropper::new();
        let CropResult::Ok(expected) = cropper.crop_homography(
            &frame,
            &Region {
                corners: first,
                ..original
            },
        ) else {
            panic!("valid first pass");
        };
        let CropResult::Ok(final_crop) = cropper.crop_homography(&frame, &region) else {
            panic!("valid second pass");
        };
        assert_ne!(expected.data, final_crop.data);
        assert_eq!(
            fit.recovery_crop(&frame, &cropper, final_crop).data,
            expected.data
        );
        let error = |p: Point| (p.x - 29.5).hypot(p.y - 29.5);
        assert!(error(region.corners[0]) < error(first[0]));
        assert!(error(region.corners[0]) < 1.);
        assert_eq!(original.corners[0].x, 45.);
        assert_eq!(original.corners[0].y, 40.);
    }

    #[test]
    fn contrast_filter_keeps_three_sides_and_journals_invalid_contours() {
        let (mut frame, mut region) = fixture();
        assert!(!retain_supported(&frame, &region));
        frame.data.fill(220);
        for y in 0..133 {
            frame.data[y * 160 + 33..y * 160 + 133].fill(30);
        }
        assert!(retain_supported(&frame, &region));
        for y in 0..133 {
            frame.data[y * 160..y * 160 + 33].fill(30);
        }
        assert!(!retain_supported(&frame, &region));
        region.corners[0].x = f32::NAN;
        assert!(retain_supported(&frame, &region));
    }

    #[test]
    fn image_boundary_is_not_a_symbol_edge() {
        let (frame, mut region) = fixture();
        for p in &mut region.corners {
            p.x -= 28.;
        }
        assert!(refine_region(&frame, &mut region).is_none());
        assert_eq!(region.corners[0].x, 5.);
    }

    #[test]
    fn rejects_invalid_buffers_and_nonfinite_coordinates() {
        let (mut frame, mut region) = fixture();
        frame.data.pop();
        assert!(refine_region(&frame, &mut region).is_none());
        frame.data.push(30);
        region.corners[0].x = f32::NAN;
        assert!(refine_region(&frame, &mut region).is_none());
    }
}
