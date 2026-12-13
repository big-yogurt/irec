use crate::data::{Frame, PixelFormat, Point};

// YOLO coordinates describe continuous box edges in [0, side].
pub(super) fn unrotate(mut p: Point, side: f32, turns: usize) -> Point {
    for _ in 0..turns {
        p = Point {
            x: p.y,
            y: side - p.x,
        };
    }
    p
}

// Ресайз в квадрат size×size с сохранением пропорций и серым фоном
pub(super) fn letterbox(frame: &Frame, size: usize) -> (Vec<u8>, f32, f32, f32) {
    let w = frame.width as usize;
    let h = frame.height as usize;
    let scale = (size as f32 / w as f32).min(size as f32 / h as f32);
    let nw = ((w as f32 * scale).round() as usize).clamp(1, size);
    let nh = ((h as f32 * scale).round() as usize).clamp(1, size);
    let pad_x = ((size - nw) / 2) as f32;
    let pad_y = ((size - nh) / 2) as f32;

    let mut out = vec![114u8; size * size];
    for dy in 0..nh {
        let sy = ((dy as f32 + 0.5) * h as f32 / nh as f32 - 0.5).clamp(0.0, (h - 1) as f32);
        let y0 = sy.floor() as usize;
        let y1 = (y0 + 1).min(h - 1);
        let fy = sy - y0 as f32;
        for dx in 0..nw {
            let sx = ((dx as f32 + 0.5) * w as f32 / nw as f32 - 0.5).clamp(0.0, (w - 1) as f32);
            let x0 = sx.floor() as usize;
            let x1 = (x0 + 1).min(w - 1);
            let fx = sx - x0 as f32;

            let v = bilerp(
                gray_at(frame, x0, y0),
                gray_at(frame, x1, y0),
                gray_at(frame, x0, y1),
                gray_at(frame, x1, y1),
                fx,
                fy,
            );
            out[(pad_y as usize + dy) * size + pad_x as usize + dx] = v;
        }
    }
    (out, scale, pad_x, pad_y)
}

fn bilerp(v00: f32, v10: f32, v01: f32, v11: f32, fx: f32, fy: f32) -> u8 {
    let top = v00 + (v10 - v00) * fx;
    let bot = v01 + (v11 - v01) * fx;
    (top + (bot - top) * fy).round().clamp(0.0, 255.0) as u8
}

fn gray_at(frame: &Frame, x: usize, y: usize) -> f32 {
    let w = frame.width as usize;
    match frame.format {
        PixelFormat::Gray8 => frame.data[y * w + x] as f32,
        PixelFormat::Bgr8 => {
            let i = (y * w + x) * 3;
            0.114 * frame.data[i] as f32
                + 0.587 * frame.data[i + 1] as f32
                + 0.299 * frame.data[i + 2] as f32
        }
        PixelFormat::Rgb8 => {
            let i = (y * w + x) * 3;
            0.299 * frame.data[i] as f32
                + 0.587 * frame.data[i + 1] as f32
                + 0.114 * frame.data[i + 2] as f32
        }
    }
}

#[test]
fn restores_rotated_box_edges_before_removing_padding() {
    // A non-square 100×50 frame letterboxed into 200×200.
    let points = [(40., 70.), (130., 40.), (160., 130.), (70., 160.)];
    for (turns, (x, y)) in points.into_iter().enumerate() {
        let p = unrotate(Point { x, y }, 200., turns);
        assert_eq!((p.x / 2., (p.y - 50.) / 2.), (20., 10.));
    }
}
