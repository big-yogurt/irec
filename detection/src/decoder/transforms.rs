// Варианты кадра, которые прогоняем через rxing при неудаче предыдущего
pub(super) enum Variant {
    Original,
    Local,
    Tight(usize, usize),
    TightOtsu(usize, usize),
    Contrast,
    Binarize,
    Downscale,
    Rotate90,
    Rotate180,
    Rotate270,
}

pub(super) fn variant_name(v: &Variant) -> &'static str {
    match v {
        Variant::Original => "original",
        Variant::Local => "local_threshold",
        Variant::TightOtsu(..) => "tight_otsu",
        Variant::Tight(..) => "tight_crop",
        Variant::Contrast => "contrast",
        Variant::Binarize => "binarize",
        Variant::Downscale => "downscale",
        Variant::Rotate90 => "rotate90",
        Variant::Rotate180 => "rotate180",
        Variant::Rotate270 => "rotate270",
    }
}

// Построить буфер яркости для конкретного варианта
pub(super) fn materialize(
    variant: &Variant,
    luma: &[u8],
    width: u32,
    height: u32,
) -> Option<(Vec<u8>, u32, u32)> {
    match variant {
        Variant::Original => Some((luma.to_vec(), width, height)),
        Variant::Contrast => {
            let min = *luma.iter().min()?;
            let max = *luma.iter().max()?;
            if max == min {
                return None;
            }
            let range = u16::from(max - min);
            let scaled = luma
                .iter()
                .map(|value| (u16::from(*value - min) * 255 / range) as u8)
                .collect();
            Some((scaled, width, height))
        }
        Variant::Binarize => Some((binarize(luma), width, height)),
        Variant::Tight(symbol_w, symbol_h) | Variant::TightOtsu(symbol_w, symbol_h) => {
            let mut pixels = vec![255; luma.len()];
            let w = width as usize;
            let h = height as usize;
            let mx = w.checked_sub(*symbol_w)? / 2;
            let my = h.checked_sub(*symbol_h)? / 2;
            if luma.len() != w.checked_mul(h)? {
                return None;
            }
            for y in my..h - my {
                let row = y * w + mx..(y + 1) * w - mx;
                pixels[row.clone()].copy_from_slice(&luma[row]);
            }
            if matches!(variant, Variant::TightOtsu(..)) {
                pixels = binarize(&pixels);
            }
            Some((pixels, width, height))
        }
        Variant::Local => {
            let image = image::GrayImage::from_raw(width, height, luma.to_vec())?;
            let blur = image::imageops::blur(&image, width.min(height) as f32 / 30.0);
            let pixels = luma
                .iter()
                .zip(blur.as_raw())
                .map(|(&pixel, &mean)| {
                    if pixel.saturating_add(5) < mean {
                        0
                    } else {
                        255
                    }
                })
                .collect();
            Some((pixels, width, height))
        }
        Variant::Downscale => downscale(luma, width, height),
        Variant::Rotate90 => Some((rotate90(luma, width, height), height, width)),
        Variant::Rotate180 => Some((rotate180(luma), width, height)),
        Variant::Rotate270 => Some((rotate270(luma, width, height), height, width)),
    }
}

// Otsu's between-class variance separates dark modules from the lighter substrate.
fn binarize(luma: &[u8]) -> Vec<u8> {
    let mut histogram = [0u64; 256];
    for pixel in luma {
        histogram[*pixel as usize] += 1;
    }
    // The white quiet zone is synthetic. Including its peak makes Otsu split
    // the quiet zone from the metal and can turn the whole symbol area black.
    histogram[255] = 0;
    let count = histogram.iter().sum::<u64>() as f64;
    let sum: f64 = histogram
        .iter()
        .enumerate()
        .map(|(value, frequency)| value as f64 * *frequency as f64)
        .sum();
    let mut lower_count = 0.0;
    let mut lower_sum = 0.0;
    let mut best = 0.0;
    let mut threshold = 127;
    for (value, frequency) in histogram.into_iter().enumerate() {
        lower_count += frequency as f64;
        lower_sum += value as f64 * frequency as f64;
        let upper_count = count - lower_count;
        if lower_count == 0.0 || upper_count == 0.0 {
            continue;
        }
        let difference = lower_sum / lower_count - (sum - lower_sum) / upper_count;
        let variance = lower_count * upper_count * difference * difference;
        if variance > best {
            best = variance;
            threshold = value as u8;
        }
    }
    luma.iter()
        .map(|pixel| if *pixel > threshold { 255 } else { 0 })
        .collect()
}

// Уменьшение вдвое усреднением 2x2, None если сторона схлопывается в ноль
fn downscale(src: &[u8], width: u32, height: u32) -> Option<(Vec<u8>, u32, u32)> {
    let (nw, nh) = (width / 2, height / 2);
    if nw == 0 || nh == 0 {
        return None;
    }

    let (width, nw, nh) = (width as usize, nw as usize, nh as usize);
    let mut dst = vec![0u8; nw * nh];
    for y in 0..nh {
        for x in 0..nw {
            let (sx, sy) = (x * 2, y * 2);
            let sum = src[sy * width + sx] as u16
                + src[sy * width + sx + 1] as u16
                + src[(sy + 1) * width + sx] as u16
                + src[(sy + 1) * width + sx + 1] as u16;
            dst[y * nw + x] = (sum / 4) as u8;
        }
    }
    Some((dst, nw as u32, nh as u32))
}

// Поворот на 90° по часовой стрелке, стороны меняются местами
fn rotate90(src: &[u8], width: u32, height: u32) -> Vec<u8> {
    let (width, height) = (width as usize, height as usize);
    let mut dst = vec![0u8; width * height];
    for y in 0..height {
        for x in 0..width {
            dst[x * height + (height - 1 - y)] = src[y * width + x];
        }
    }
    dst
}

// Разворот буфера
fn rotate180(src: &[u8]) -> Vec<u8> {
    let mut dst = src.to_vec();
    dst.reverse();
    dst
}

// Поворот на 270° по часовой стрелке, стороны меняются местами
fn rotate270(src: &[u8], width: u32, height: u32) -> Vec<u8> {
    let (width, height) = (width as usize, height as usize);
    let mut dst = vec![0u8; width * height];
    for y in 0..height {
        for x in 0..width {
            dst[(width - 1 - x) * height + y] = src[y * width + x];
        }
    }
    dst
}

#[test]
fn rotations_preserve_rectangular_pixels() {
    let source = [1, 2, 3, 4, 5, 6];
    assert_eq!(rotate270(&source, 3, 2), [3, 6, 2, 5, 1, 4]);
    assert_eq!(rotate270(&source, 2, 3), [2, 4, 6, 1, 3, 5]);
    assert_eq!(rotate270(&rotate90(&source, 2, 3), 3, 2), source);
}

#[test]
fn local_threshold_separates_dark_modules_on_both_sides_of_a_gradient() {
    let (w, h) = (120, 90);
    let mut image: Vec<u8> = (0..w * h).map(|i| (70 + i % w) as u8).collect();
    let centers = [45 * w + 18, 45 * w + 102];
    for index in centers {
        image[index] -= 40;
    }
    let (binary, width, height) = materialize(&Variant::Local, &image, w as u32, h as u32).unwrap();
    assert_eq!((width, height), (120, 90));
    for index in centers {
        assert_eq!(binary[index], 0);
        assert_eq!(binary[index + 1], 255);
    }
}

#[test]
fn tight_crop_removes_context_without_stretching_rectangles() {
    let source = vec![40; 10 * 8];
    let (result, w, h) = materialize(&Variant::Tight(6, 2), &source, 10, 8).unwrap();
    assert_eq!((w, h), (10, 8));
    for (i, &pixel) in result.iter().enumerate() {
        let inside = (2..8).contains(&(i % 10)) && (3..5).contains(&(i / 10));
        assert_eq!(pixel, if inside { 40 } else { 255 });
    }
    assert!(materialize(&Variant::Tight(12, 2), &source, 10, 8).is_none());
}

#[test]
fn tight_otsu_ignores_dark_surroundings() {
    let mut image = vec![0; 8 * 4];
    image[10..14].copy_from_slice(&[150, 180, 150, 180]);
    image[18..22].copy_from_slice(&[180, 150, 180, 150]);
    let (binary, w, h) = materialize(&Variant::TightOtsu(4, 2), &image, 8, 4).unwrap();
    assert_eq!((w, h), (8, 4));
    let mut expected = vec![255; 32];
    for index in [10, 12, 19, 21] {
        expected[index] = 0;
    }
    assert_eq!(binary, expected);
}
