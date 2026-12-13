use crate::data::{Point, Region};
use crate::error::{AppError, Result};
use crate::geometry::quad_iou;

pub(super) fn parse(
    out: &[f32],
    shape: &[i64],
    conf: f32,
    nms_thr: f32,
    scale: f32,
    pad_x: f32,
    pad_y: f32,
) -> Result<Vec<Region>> {
    let (num, attrs, transposed) = match *shape {
        [1, rows, 18] if rows > 0 => (rows as usize, 18, false),
        [1, 17, rows] if rows > 0 => (rows as usize, 17, true),
        _ => {
            return Err(AppError::Detect(format!(
                "unsupported pose output shape: {shape:?}"
            )));
        }
    };
    if num.checked_mul(attrs) != Some(out.len()) {
        return Err(AppError::Detect("invalid pose output size".into()));
    }
    let kpt = attrs - 12;

    let val = |i: usize, a: usize| -> f32 {
        if transposed {
            out[a * num + i]
        } else {
            out[i * attrs + a]
        }
    };

    let mut cand = Vec::new();
    for i in 0..num {
        let score = val(i, 4);
        if !score.is_finite() || score < conf {
            continue;
        }

        let mut corners = [Point { x: 0.0, y: 0.0 }; 4];
        for (j, corner) in corners.iter_mut().enumerate() {
            *corner = Point {
                x: (val(i, kpt + j * 3) - pad_x) / scale,
                y: (val(i, kpt + j * 3 + 1) - pad_y) / scale,
            };
        }

        cand.push(Region { score, corners });
    }

    Ok(if transposed { nms(cand, nms_thr) } else { cand })
}

fn nms(mut candidates: Vec<Region>, threshold: f32) -> Vec<Region> {
    candidates.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut keep: Vec<Region> = Vec::new();
    for candidate in candidates {
        if !keep
            .iter()
            .any(|other| overlaps(other, &candidate, threshold))
        {
            keep.push(candidate);
        }
    }
    keep
}

fn overlaps(a: &Region, b: &Region, threshold: f32) -> bool {
    quad_iou(&a.corners, &b.corners) > f64::from(threshold)
}

struct Group {
    anchor: Region,
    mean: Region,
    weight: f32,
}

impl Group {
    fn include(&mut self, candidate: Region) {
        let mut corners = candidate.corners;
        let error = |offset: usize| {
            self.anchor
                .corners
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let q = corners[(i + offset) % 4];
                    (p.x - q.x).powi(2) + (p.y - q.y).powi(2)
                })
                .sum::<f32>()
        };
        let shift = (0..4)
            .min_by(|&a, &b| error(a).total_cmp(&error(b)))
            .unwrap_or(0);
        corners.rotate_left(shift);
        self.weight += candidate.score;
        if self.weight > 0.0 {
            let fraction = candidate.score / self.weight;
            for (p, q) in self.mean.corners.iter_mut().zip(corners) {
                p.x += (q.x - p.x) * fraction;
                p.y += (q.y - p.y) * fraction;
            }
        }
    }
}

// Compare with the strongest observation so moving the average cannot
// gradually absorb a neighbouring symbol.
pub(super) fn fuse_rotations(mut candidates: Vec<Region>, threshold: f32) -> Vec<Region> {
    candidates.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut groups: Vec<Group> = Vec::new();
    for candidate in candidates {
        let group = groups
            .iter_mut()
            .find(|g| overlaps(&g.anchor, &candidate, threshold));
        if let Some(group) = group {
            group.include(candidate);
        } else {
            groups.push(Group {
                anchor: candidate,
                mean: candidate,
                weight: candidate.score,
            });
        }
    }
    groups.into_iter().map(|group| group.mean).collect()
}

#[test]
fn fusion_aligns_corners_and_keeps_separate_symbols() {
    let square = |x: f32, score| Region {
        score,
        corners: [
            Point { x, y: 0. },
            Point { x: x + 10., y: 0. },
            Point { x: x + 10., y: 10. },
            Point { x, y: 10. },
        ],
    };
    let mut rotated = square(1., 0.9);
    rotated.corners.rotate_left(1);
    let regions = fuse_rotations(vec![square(0., 0.7), square(20., 0.6), rotated], 0.45);
    assert_eq!(regions.len(), 2);
    assert_eq!(regions[0].score, 0.9);
    assert_eq!(regions[1].score, 0.6);
    let left = regions[0]
        .corners
        .iter()
        .map(|p| p.x)
        .reduce(f32::min)
        .unwrap();
    assert!((left - 0.9 / 1.6).abs() < 1e-5);
}
