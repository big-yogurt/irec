//! Deterministic local input. The code still passes through detection and decoding.
use super::base::{CamPace, Camera, FrameSender, Stop};
use crate::{
    data::{Frame, PixelFormat},
    error::Result,
};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

pub struct DemoCamera(pub String);

const WIDTH: usize = 640;
const HEIGHT: usize = 480;
const MODULE: usize = 12;
const SIDE: usize = MODULE * 14;
// ECC200 encoding of the public test string IREC-01, one 14-bit row per element.
const SYMBOL: [u16; 14] = [
    10922, 11791, 10392, 11977, 15212, 8329, 9990, 9259, 11000, 14323, 14822, 15537, 9604, 16383,
];

fn render(elapsed: f64) -> Vec<u8> {
    let mut image = vec![240; WIDTH * HEIGHT];
    let x = (WIDTH - SIDE) / 2;
    let y = (HEIGHT - SIDE) / 2;
    let left = x.saturating_add_signed((elapsed.sin() * 142.) as isize);
    let top = y.saturating_add_signed(((elapsed * 1.6).sin() * 48.) as isize);
    // Alternate printed and dot-peened modules. Both encode the same payload.
    let dotted = elapsed.rem_euclid(8.0) >= 4.0;
    for (row, bits) in SYMBOL.iter().enumerate() {
        for column in 0..14 {
            if bits & (8192 >> column) == 0 {
                continue;
            }
            for dy in 0..MODULE {
                let start = (top + row * MODULE + dy) * WIDTH + left + column * MODULE;
                let line = &mut image[start..start + MODULE];
                if dotted {
                    let center = MODULE / 2;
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
        &self.0
    }

    fn run(&mut self, sender: FrameSender, stop: Stop, pace: Arc<CamPace>) -> Result<()> {
        let start = Instant::now();
        while !stop.is_stopped() {
            let now = Instant::now();
            let data = render(start.elapsed().as_secs_f64());
            sender.send(Frame {
                camera_id: self.0.clone(),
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
    let frame = render(0.);
    assert_ne!(frame, render(1.));
    assert!(
        render(4.).iter().filter(|&&v| v == 12).count()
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
}
