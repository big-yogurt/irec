use crate::data::Point;

use super::{Crop, Shot};

// Собрать буфер окна из кадра
pub(super) fn render(shot: &Shot) -> Vec<u32> {
    let mut buf = Vec::with_capacity(shot.gray.len());
    for &v in &shot.gray {
        let v = v as u32;
        buf.push((v << 16) | (v << 8) | v);
    }
    for region in &shot.regions {
        draw_quad(&mut buf, shot.w, shot.h, &region.corners);
    }
    buf
}

// Четырёхугольник по 4 углам зелёными линиями
fn draw_quad(buf: &mut [u32], w: usize, h: usize, corners: &[Point; 4]) {
    for i in 0..4 {
        draw_line(buf, w, h, corners[i], corners[(i + 1) % 4]);
    }
}

// Линия по алгоритму Брезенхэма
fn draw_line(buf: &mut [u32], w: usize, h: usize, a: Point, b: Point) {
    let mut x0 = a.x as i64;
    let mut y0 = a.y as i64;
    let x1 = b.x as i64;
    let y1 = b.y as i64;

    let dx = (x1 - x0).abs();
    let dy = -(y1 - y0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;

    loop {
        put_pixel(buf, w, h, x0, y0);
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            err += dx;
            y0 += sy;
        }
    }
}

fn put_pixel(buf: &mut [u32], w: usize, h: usize, x: i64, y: i64) {
    if x < 0 || y < 0 || x as usize >= w || y as usize >= h {
        return;
    }
    buf[y as usize * w + x as usize] = 0x0000_FF00;
}

// Кадр в буфер яркости
pub(super) fn draw_insets(
    buf: &mut [u32],
    w: usize,
    h: usize,
    before: Option<&Crop>,
    after: Option<&Crop>,
) {
    let margin = 8usize;
    let gap = 6usize;
    let side = (w.min(h) / 3).clamp(56, 140);
    if side + margin + 2 >= w || side + margin + 2 >= h {
        return;
    }

    let y0 = h - side - margin;

    let x_after = w - side - margin;
    if let Some(c) = after {
        draw_inset_at(buf, w, h, c, (x_after, y0), side, 0x0000_FF00);
    }

    if x_after > side + gap {
        let x_before = x_after - side - gap;
        if let Some(c) = before {
            draw_inset_at(buf, w, h, c, (x_before, y0), side, 0x00A0_A0A0);
        }
    }
}

// Одна врезка: область масштабируем ближайшим соседом и обводим рамкой
fn draw_inset_at(
    buf: &mut [u32],
    w: usize,
    h: usize,
    crop: &Crop,
    (x0, y0): (usize, usize),
    side: usize,
    border: u32,
) {
    if crop.w == 0 || crop.h == 0 || x0 + side > w || y0 + side > h {
        return;
    }

    for dy in 0..side {
        let sy = dy * crop.h / side;
        for dx in 0..side {
            let sx = dx * crop.w / side;
            let v = crop.gray[sy * crop.w + sx] as u32;
            buf[(y0 + dy) * w + x0 + dx] = (v << 16) | (v << 8) | v;
        }
    }

    if x0 >= 1 && y0 >= 1 {
        draw_border(buf, w, h, (x0 - 1, y0 - 1), side + 2, side + 2, border);
    }
}

// Прямоугольная рамка в 1 пиксель
fn draw_border(
    buf: &mut [u32],
    w: usize,
    h: usize,
    (x, y): (usize, usize),
    rw: usize,
    rh: usize,
    color: u32,
) {
    for xx in x..(x + rw).min(w) {
        if y < h {
            buf[y * w + xx] = color;
        }
        let yb = y + rh - 1;
        if yb < h {
            buf[yb * w + xx] = color;
        }
    }
    for yy in y..(y + rh).min(h) {
        if x < w {
            buf[yy * w + x] = color;
        }
        let xr = x + rw - 1;
        if xr < w {
            buf[yy * w + xr] = color;
        }
    }
}

// Надпись fps на тёмной подложке в левом верхнем углу
