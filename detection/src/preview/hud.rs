pub(super) fn draw_fps(buf: &mut [u32], w: usize, h: usize, fps: u32) {
    let text = format!("fps: {fps}");
    let scale = 2usize;
    let pad = 3usize;
    let box_w = text.len() * 6 * scale + pad * 2;
    let box_h = 7 * scale + pad * 2;

    fill_rect(buf, w, h, (0, 0), box_w, box_h, 0x0000_0000);
    draw_text(buf, w, h, (pad, pad), &text, scale, 0x00FF_FFFF);
}

// Залить прямоугольник
fn fill_rect(
    buf: &mut [u32],
    w: usize,
    h: usize,
    (x, y): (usize, usize),
    rw: usize,
    rh: usize,
    color: u32,
) {
    for yy in y..(y + rh).min(h) {
        for xx in x..(x + rw).min(w) {
            buf[yy * w + xx] = color;
        }
    }
}

// Отрисовать строку пиксельным шрифтом
fn draw_text(
    buf: &mut [u32],
    w: usize,
    h: usize,
    (x, y): (usize, usize),
    text: &str,
    scale: usize,
    color: u32,
) {
    let mut cx = x;
    for ch in text.chars() {
        if let Some(rows) = glyph(ch) {
            for (ry, row) in rows.iter().enumerate() {
                for (rx, cell) in row.bytes().enumerate() {
                    if cell != b'#' {
                        continue;
                    }
                    for sy in 0..scale {
                        for sx in 0..scale {
                            let px = cx + rx * scale + sx;
                            let py = y + ry * scale + sy;
                            if px < w && py < h {
                                buf[py * w + px] = color;
                            }
                        }
                    }
                }
            }
        }
        cx += 6 * scale;
    }
}

// Пиксельный шрифт 5x7, только нужные символы
fn glyph(c: char) -> Option<[&'static str; 7]> {
    let g = match c {
        '0' => [
            ".###.", "#...#", "#..##", "#.#.#", "##..#", "#...#", ".###.",
        ],
        '1' => [
            "..#..", ".##..", "..#..", "..#..", "..#..", "..#..", ".###.",
        ],
        '2' => [
            ".###.", "#...#", "....#", "...#.", "..#..", ".#...", "#####",
        ],
        '3' => [
            "####.", "....#", "....#", ".###.", "....#", "....#", "####.",
        ],
        '4' => [
            "...#.", "..##.", ".#.#.", "#..#.", "#####", "...#.", "...#.",
        ],
        '5' => [
            "#####", "#....", "####.", "....#", "....#", "#...#", ".###.",
        ],
        '6' => [
            ".###.", "#....", "#....", "####.", "#...#", "#...#", ".###.",
        ],
        '7' => [
            "#####", "....#", "...#.", "..#..", ".#...", ".#...", ".#...",
        ],
        '8' => [
            ".###.", "#...#", "#...#", ".###.", "#...#", "#...#", ".###.",
        ],
        '9' => [
            ".###.", "#...#", "#...#", ".####", "....#", "....#", ".###.",
        ],
        'f' => [
            "..###", ".#...", ".#...", "###..", ".#...", ".#...", ".#...",
        ],
        'p' => [
            "####.", "#...#", "#...#", "####.", "#....", "#....", "#....",
        ],
        's' => [
            ".####", "#....", "#....", ".###.", "....#", "....#", "####.",
        ],
        ':' => [
            ".....", "..#..", "..#..", ".....", "..#..", "..#..", ".....",
        ],
        _ => return None,
    };
    Some(g)
}
