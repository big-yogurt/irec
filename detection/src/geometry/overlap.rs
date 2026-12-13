use crate::data::Point;

/// Intersection over union for two cyclic, convex quadrilaterals.
pub fn quad_iou(a: &[Point; 4], b: &[Point; 4]) -> f64 {
    let a = a.map(|p| [f64::from(p.x), f64::from(p.y)]);
    let b = b.map(|p| [f64::from(p.x), f64::from(p.y)]);
    if !convex(&a) || !convex(&b) {
        return 0.0;
    }
    let orientation = signed_area(&b).signum();
    let mut intersection = a.to_vec();
    for index in 0..b.len() {
        let start = b[index];
        let end = b[(index + 1) % b.len()];
        let distance = |point| orientation * cross(start, end, point);
        let Some(mut previous) = intersection.last().copied() else {
            return 0.0;
        };
        let mut previous_distance = distance(previous);
        let mut clipped = Vec::new();
        for current in intersection {
            let current_distance = distance(current);
            if (previous_distance >= 0.0) != (current_distance >= 0.0) {
                let fraction = previous_distance / (previous_distance - current_distance);
                clipped.push([
                    previous[0] + fraction * (current[0] - previous[0]),
                    previous[1] + fraction * (current[1] - previous[1]),
                ]);
            }
            if current_distance >= 0.0 {
                clipped.push(current);
            }
            previous = current;
            previous_distance = current_distance;
        }
        intersection = clipped;
    }
    let overlap = signed_area(&intersection).abs();
    let union = signed_area(&a).abs() + signed_area(&b).abs() - overlap;
    (overlap / union).clamp(0.0, 1.0)
}

fn convex(points: &[[f64; 2]; 4]) -> bool {
    let sign = signed_area(points).signum();
    (0..4).all(|i| sign * cross(points[i], points[(i + 1) % 4], points[(i + 2) % 4]) > 0.0)
}

fn signed_area(points: &[[f64; 2]]) -> f64 {
    points
        .iter()
        .zip(points.iter().cycle().skip(1))
        .map(|(a, b)| a[0] * b[1] - a[1] * b[0])
        .sum::<f64>()
        / 2.0
}

fn cross(a: [f64; 2], b: [f64; 2], p: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_symbol_contours_even_when_bounding_boxes_overlap() {
        let first = [[0., 0.], [1., 0.], [11., 10.], [10., 10.]].map(|[x, y]| Point { x, y });
        let mut second = first.map(|point| Point {
            x: point.x + 2.,
            y: point.y,
        });
        assert_eq!(quad_iou(&first, &second), 0.0);
        second = first.map(|point| Point {
            x: point.x + 0.5,
            y: point.y,
        });
        second.reverse();
        assert!((quad_iou(&first, &second) - 1.0 / 3.0).abs() < 1e-9);
        assert_eq!(quad_iou(&first, &first), 1.0);
    }
}
