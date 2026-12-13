//! Вырезание и выравнивание области кода.
//!
//! Гомографический warp: строится H по четырём углам области,
//! затем обратное преобразование даёт для каждого пикселя выровненной
//! области координату в исходном кадре. Если H вырождена — отклоняем
//! кандидат как непригодную геометрию (invalid_geometry).

use crate::data::{Frame, PixelFormat, Point, Region};
use crate::geometry::homography::{
    HomographyError, Point2, apply_homography, build_homography, invert_homography,
};

/// Результат вырезания области.
pub enum CropResult {
    /// Выровненная область готова.
    Ok(Frame),
    /// Гомография вырождена или не построена.
    Degenerate(HomographyError),
}

pub struct Cropper {
    width: usize,
    height: usize,
}

impl Cropper {
    pub fn new() -> Self {
        Self::with_profile(&crate::config::RectificationConfig::default())
    }

    pub fn with_profile(profile: &crate::config::RectificationConfig) -> Self {
        Self {
            width: profile.width as usize,
            height: profile.height as usize,
        }
    }

    /// Вырезать и выровнять область по гомографии.
    ///
    /// Четырёхугольник отображается в область заданного профилем размера.
    /// Обратное преобразование H⁻¹ сэмплирует исходный кадр.
    pub fn crop_homography(&self, frame: &Frame, region: &Region) -> CropResult {
        let c = order_corners(region.corners);

        // A small margin retains timing and finder modules when a predicted
        // corner falls just inside the symbol. Quiet padding is added after sampling.
        let margin_x = (self.width / 8).max(4);
        let margin_y = (self.height / 8).max(4);
        let right = (margin_x + self.width - 1) as f32;
        let bottom = (margin_y + self.height - 1) as f32;
        let left = margin_x as f32;
        let top = margin_y as f32;
        let dst = [
            Point2 { x: left, y: top },
            Point2 { x: right, y: top },
            Point2 {
                x: right,
                y: bottom,
            },
            Point2 { x: left, y: bottom },
        ];
        let width = self.width + 2 * margin_x;
        let height = self.height + 2 * margin_y;

        let src = [
            Point2 {
                x: c[0].x,
                y: c[0].y,
            },
            Point2 {
                x: c[1].x,
                y: c[1].y,
            },
            Point2 {
                x: c[2].x,
                y: c[2].y,
            },
            Point2 {
                x: c[3].x,
                y: c[3].y,
            },
        ];

        // Строим H: кадр → выровненная область.
        let h = match build_homography(&src, &dst) {
            Ok(h) => h,
            Err(err) => return CropResult::Degenerate(err),
        };

        // Обратная H: выровненная область → кадр.
        let inv = match invert_homography(&h) {
            Some(inv) => inv,
            None => return CropResult::Degenerate(HomographyError::Degenerate),
        };

        let mut data = vec![255u8; width * height];

        for oy in 0..height {
            for ox in 0..width {
                // Пиксель выровненной области → координата в исходном кадре.
                let mapped = match apply_homography(
                    &inv,
                    &Point2 {
                        x: ox as f32,
                        y: oy as f32,
                    },
                ) {
                    Some(p) => p,
                    None => return CropResult::Degenerate(HomographyError::NumericalFailure),
                };

                data[oy * width + ox] = sample_bilinear(frame, mapped.x, mapped.y);
            }
        }

        CropResult::Ok(Frame {
            camera_id: frame.camera_id.clone(),
            captured_at: frame.captured_at,
            width: width as u32,
            height: height as u32,
            format: PixelFormat::Gray8,
            data,
        })
    }

    pub(crate) fn symbol_size(&self) -> (usize, usize) {
        (self.width, self.height)
    }

    // Белая тихая зона вокруг выровненной области.
    pub fn quiet_zone(&self, crop: &Frame) -> Frame {
        let w = crop.width as usize;
        let h = crop.height as usize;
        let margin = (w.max(h) / 8).max(4);
        let ow = w + 2 * margin;
        let oh = h + 2 * margin;

        let mut data = vec![255u8; ow * oh];
        for y in 0..h {
            let src = y * w;
            let dst = (y + margin) * ow + margin;
            data[dst..dst + w].copy_from_slice(&crop.data[src..src + w]);
        }

        Frame {
            camera_id: crop.camera_id.clone(),
            captured_at: crop.captured_at,
            width: ow as u32,
            height: oh as u32,
            format: PixelFormat::Gray8,
            data,
        }
    }
}

// Упорядочить 4 угла как [ВЛ, ВП, НП, НЛ] по их положению
pub fn order_corners(c: [Point; 4]) -> [Point; 4] {
    let cx = (c[0].x + c[1].x + c[2].x + c[3].x) / 4.0;
    let cy = (c[0].y + c[1].y + c[2].y + c[3].y) / 4.0;

    let mut ordered = c;
    ordered.sort_by(|a, b| {
        let aa = (a.y - cy).atan2(a.x - cx);
        let ab = (b.y - cy).atan2(b.x - cx);
        aa.total_cmp(&ab)
    });

    let mut start = 0;
    let mut best = ordered[0].x + ordered[0].y;
    for (i, p) in ordered.iter().enumerate().skip(1) {
        if p.x + p.y < best {
            best = p.x + p.y;
            start = i;
        }
    }
    ordered.rotate_left(start);
    ordered
}

// Билинейная выборка из кадра
pub(super) fn sample_bilinear(frame: &Frame, x: f32, y: f32) -> u8 {
    let w = frame.width as usize;
    let h = frame.height as usize;
    if x < 0.0 || y < 0.0 || x > (w - 1) as f32 || y > (h - 1) as f32 {
        return 255;
    }

    let x0 = x.floor() as usize;
    let y0 = y.floor() as usize;
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;

    let top = gray_at(frame, x0, y0) as f32
        + (gray_at(frame, x1, y0) as f32 - gray_at(frame, x0, y0) as f32) * fx;
    let bot = gray_at(frame, x0, y1) as f32
        + (gray_at(frame, x1, y1) as f32 - gray_at(frame, x0, y1) as f32) * fx;
    (top + (bot - top) * fy).round().clamp(0.0, 255.0) as u8
}

fn gray_at(frame: &Frame, x: usize, y: usize) -> u8 {
    let w = frame.width as usize;
    match frame.format {
        PixelFormat::Gray8 => frame.data[y * w + x],
        PixelFormat::Bgr8 => {
            let i = (y * w + x) * 3;
            (0.114 * frame.data[i] as f32
                + 0.587 * frame.data[i + 1] as f32
                + 0.299 * frame.data[i + 2] as f32) as u8
        }
        PixelFormat::Rgb8 => {
            let i = (y * w + x) * 3;
            (0.299 * frame.data[i] as f32
                + 0.587 * frame.data[i + 1] as f32
                + 0.114 * frame.data[i + 2] as f32) as u8
        }
    }
}

impl Default for Cropper {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gray_frame(w: u32, h: u32, val: u8) -> Frame {
        Frame {
            camera_id: "test".into(),
            captured_at: std::time::SystemTime::now(),
            width: w,
            height: h,
            format: PixelFormat::Gray8,
            data: vec![val; (w * h) as usize],
        }
    }

    #[test]
    fn homography_crop_produces_square() {
        let frame = gray_frame(200, 200, 128);
        let region = Region {
            corners: [
                Point { x: 10.0, y: 10.0 },
                Point { x: 110.0, y: 10.0 },
                Point { x: 110.0, y: 110.0 },
                Point { x: 10.0, y: 110.0 },
            ],
            score: 0.9,
        };

        let cropper = Cropper::new();
        let result = cropper.crop_homography(&frame, &region);
        assert!(
            matches!(result, CropResult::Ok(_)),
            "homography must succeed for axis-aligned square"
        );

        if let CropResult::Ok(cropped) = result {
            assert_eq!(cropped.width, cropped.height, "output must be square");
            assert!(cropped.width >= 32);
        }
    }

    #[test]
    fn degenerate_homography_is_rejected() {
        let frame = gray_frame(200, 200, 128);
        // Все точки на одной прямой — вырожденная гомография.
        let region = Region {
            corners: [
                Point { x: 0.0, y: 0.0 },
                Point { x: 10.0, y: 10.0 },
                Point { x: 20.0, y: 20.0 },
                Point { x: 30.0, y: 30.0 },
            ],
            score: 0.9,
        };

        let cropper = Cropper::new();
        let result = cropper.crop_homography(&frame, &region);
        assert!(
            matches!(result, CropResult::Degenerate(_)),
            "collinear must be rejected"
        );
    }
}
