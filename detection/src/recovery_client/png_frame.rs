use std::io::Cursor;
use std::time::SystemTime;

use image::{DynamicImage, GrayImage, ImageFormat, ImageReader, Limits};

use crate::data::{Frame, PixelFormat};

const MAX_DIMENSION: u32 = 2048;

// Кадр (ч/б) в PNG
pub(super) fn encode(frame: &Frame) -> Option<Vec<u8>> {
    let gray = to_gray(frame);
    let img = GrayImage::from_raw(frame.width, frame.height, gray)?;

    let mut buf = Vec::new();
    DynamicImage::ImageLuma8(img)
        .write_to(&mut Cursor::new(&mut buf), ImageFormat::Png)
        .ok()?;
    Some(buf)
}

// Ответ сервиса обратно в ч/б кадр
pub(super) fn decode(bytes: &[u8], camera_id: &str, captured_at: SystemTime) -> Option<Frame> {
    // The pixel decoder can finish before reading the IEND chunk.
    let mut validator = png::Decoder::new(Cursor::new(bytes));
    validator.set_ignore_text_chunk(true);
    validator.set_ignore_iccp_chunk(true);
    let header = validator.read_header_info().ok()?;
    if header.width > MAX_DIMENSION || header.height > MAX_DIMENSION {
        return None;
    }
    validator.read_info().ok()?.finish().ok()?;

    let mut reader = ImageReader::with_format(Cursor::new(bytes), ImageFormat::Png);
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let img = reader.decode().ok()?;
    let luma = img.to_luma8();
    let (w, h) = (luma.width(), luma.height());

    Some(Frame {
        camera_id: camera_id.to_string(),
        captured_at,
        width: w,
        height: h,
        format: PixelFormat::Gray8,
        data: luma.into_raw(),
    })
}

// Данные кадра как непрерывный ч/б буфер
fn to_gray(frame: &Frame) -> Vec<u8> {
    match frame.format {
        PixelFormat::Gray8 => frame.data.clone(),
        PixelFormat::Bgr8 => frame
            .data
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| (0.114 * p[0] as f32 + 0.587 * p[1] as f32 + 0.299 * p[2] as f32) as u8)
            .collect(),
        PixelFormat::Rgb8 => frame
            .data
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| (0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32) as u8)
            .collect(),
    }
}
