//! Deterministic local input. The code still passes through detection and decoding.
use super::base::{CamPace, Camera, FrameSender, Stop};
use crate::{
    data::{Frame, PixelFormat},
    error::Result,
};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

pub struct DemoCamera {
    id: String,
    modules: u32,
    rows: Vec<u32>,
}

const WIDTH: usize = 640;
const HEIGHT: usize = 480;
const MODULE: usize = 12;
const SIDE: usize = MODULE * 14;
// ECC200 encoding of the public test string IREC-01, one 14-bit row per element.
const SYMBOL: [u16; 14] = [
    10922, 11791, 10392, 11977, 15212, 8329, 9990, 9259, 11000, 14323, 14822, 15537, 9604, 16383,
];
// ECC200 encoding of IREC-02, same 14×14 module layout as IREC-01.
const SYMBOL_02: [u16; 14] = [
    10922, 11791, 10388, 11957, 15176, 8217, 10732, 9123, 12216, 9403, 9970, 9761, 9988, 16383,
];
const SYMBOL_BIN: [u16; 12] = [
    2730, 2753, 2176, 2577, 2102, 3799, 2710, 2071, 3638, 3725, 3490, 4095,
];

impl DemoCamera {
    pub fn new(id: String) -> Self {
        let (modules, rows) = if id == "demo-02" {
            (14, SYMBOL_02.iter().copied().map(u32::from).collect())
        } else if id == "demo-bin" {
            (12, SYMBOL_BIN.iter().copied().map(u32::from).collect())
        } else {
            irec01()
        };
        Self { id, modules, rows }
    }
}

fn irec01() -> (u32, Vec<u32>) {
    (14, SYMBOL.iter().copied().map(u32::from).collect())
}

fn render_symbol(elapsed: f64, modules: u32, rows: &[u32]) -> Vec<u8> {
    let mut image = vec![240; WIDTH * HEIGHT];
    let columns = modules as usize;
    let height = rows.len();
    let module = (SIDE / columns.max(height)).max(4);
    let side = module * columns.max(height);
    let x = (WIDTH - side) / 2;
    let y = (HEIGHT - side) / 2;
    let left = x.saturating_add_signed((elapsed.sin() * 142.) as isize);
    let top = y.saturating_add_signed(((elapsed * 1.6).sin() * 48.) as isize);
    // Alternate printed and dot-peened modules. Both encode the same payload.
    let dotted = elapsed.rem_euclid(8.0) >= 4.0;
    let msb = 1u32 << (columns - 1);
    for (row, bits) in rows.iter().enumerate() {
        for column in 0..columns {
            if bits & (msb >> column) == 0 {
                continue;
            }
            for dy in 0..module {
                let start = (top + row * module + dy) * WIDTH + left + column * module;
                let line = &mut image[start..start + module];
                if dotted {
                    let center = module / 2;
                    for (dx, pixel) in line.iter_mut().enumerate() {
                        if dx.abs_diff(center).pow(2) + dy.abs_diff(center).pow(2) <= 16 {
                            *pixel = 12;
                        }
                    }
                } else {
                    line.fill(12);
                }
            }
        }
    }
    image
}

impl Camera for DemoCamera {
    fn id(&self) -> &str {
        &self.id
    }

    fn run(&mut self, sender: FrameSender, stop: Stop, pace: Arc<CamPace>) -> Result<()> {
        let start = Instant::now();
        while !stop.is_stopped() {
            let now = Instant::now();
            let data = render_symbol(start.elapsed().as_secs_f64(), self.modules, &self.rows);
            sender.send(Frame {
                camera_id: self.id.clone(),
                captured_at: SystemTime::now(),
                width: WIDTH as u32,
                height: HEIGHT as u32,
                format: PixelFormat::Gray8,
                data,
            })?;
            let interval = pace.interval().max(Duration::from_millis(40));
            while !stop.is_stopped() && now.elapsed() < interval {
                std::thread::sleep(
                    interval
                        .saturating_sub(now.elapsed())
                        .min(Duration::from_millis(40)),
                );
            }
        }
        Ok(())
    }
}

#[test]
fn demo_moves_a_decodable_symbol() {
    use crate::{config::RecognitionConfig, decoder::Reader};
    let (modules, rows) = irec01();
    let frame = render_symbol(0., modules, &rows);
    assert_ne!(frame, render_symbol(1., modules, &rows));
    assert!(
        render_symbol(4., modules, &rows)
            .iter()
            .filter(|&&v| v == 12)
            .count()
            < frame.iter().filter(|&&v| v == 12).count()
    );
    let image = Frame {
        camera_id: "demo".into(),
        captured_at: SystemTime::now(),
        width: WIDTH as u32,
        height: HEIGHT as u32,
        format: PixelFormat::Gray8,
        data: frame,
    };
    let reader = Reader::new(&RecognitionConfig::default(), 500);
    assert_eq!(reader.read_roi(&image).text.as_deref(), Some("IREC-01"));
    let second: Vec<u32> = SYMBOL_02.iter().copied().map(u32::from).collect();
    let other = Frame {
        camera_id: "demo-02".into(),
        captured_at: SystemTime::now(),
        width: WIDTH as u32,
        height: HEIGHT as u32,
        format: PixelFormat::Gray8,
        data: render_symbol(0., 14, &second),
    };
    assert_eq!(reader.read_roi(&other).text.as_deref(), Some("IREC-02"));
    let binary: Vec<u32> = SYMBOL_BIN.iter().copied().map(u32::from).collect();
    let payload = Frame {
        camera_id: "demo-bin".into(),
        captured_at: SystemTime::now(),
        width: WIDTH as u32,
        height: HEIGHT as u32,
        format: PixelFormat::Gray8,
        data: render_symbol(0., 12, &binary),
    };
    let read = reader.read_roi(&payload);
    assert_eq!(read.bytes.as_deref(), Some(&[0x00, b'A', 0xff][..]));
    assert_eq!(read.text.as_deref(), Some("0041ff"));
}
