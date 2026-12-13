use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use minifb::{Key, Window, WindowOptions};

use super::{
    Crop, Shot,
    drawing::{draw_insets, render},
    hud::draw_fps,
};

// Цикл окна: ждём первый кадр, открываем окно, крутим поток
pub(super) fn run_window(
    receiver: Receiver<Shot>,
    crop_receiver: Receiver<Crop>,
    restored_receiver: Receiver<Crop>,
) {
    let first = match receiver.recv() {
        Ok(shot) => shot,
        Err(_) => return,
    };

    let mut window = match Window::new(
        "RDM-Vision preview",
        first.w,
        first.h,
        WindowOptions::default(),
    ) {
        Ok(win) => win,
        Err(err) => {
            tracing::warn!(error = %err, "failed to open preview window");
            return;
        }
    };
    window.set_target_fps(60);

    let (w, h) = (first.w, first.h);
    let mut pixels = render(&first);

    let mut fps = 0u32;
    let mut shown = 0u32;
    let mut mark = Instant::now();

    let mut crop_before: Option<Crop> = None;
    let mut crop_after: Option<Crop> = None;

    while window.is_open() && !window.is_key_down(Key::Escape) {
        loop {
            match receiver.try_recv() {
                Ok(shot) => {
                    pixels = render(&shot);
                    shown += 1;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }

        loop {
            match crop_receiver.try_recv() {
                Ok(shot) => crop_before = Some(shot),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => break,
            }
        }

        loop {
            match restored_receiver.try_recv() {
                Ok(shot) => crop_after = Some(shot),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => break,
            }
        }

        if mark.elapsed() >= Duration::from_secs(1) {
            fps = shown;
            shown = 0;
            mark = Instant::now();
        }

        draw_fps(&mut pixels, w, h, fps);
        draw_insets(&mut pixels, w, h, crop_before.as_ref(), crop_after.as_ref());

        if window.update_with_buffer(&pixels, w, h).is_err() {
            break;
        }
    }
}
