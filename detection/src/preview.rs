use crate::data::{Frame, PixelFormat, Region};
use std::sync::mpsc::{SyncSender, TrySendError, sync_channel};
use std::thread::JoinHandle;

mod drawing;
mod hud;
mod window;

use window::run_window;

struct Shot {
    w: usize,
    h: usize,
    gray: Vec<u8>,
    regions: Vec<Region>,
}

struct Crop {
    w: usize,
    h: usize,
    gray: Vec<u8>,
}

pub struct Preview {
    sender: Option<SyncSender<Shot>>,
    crop_sender: Option<SyncSender<Crop>>,
    restored_sender: Option<SyncSender<Crop>>,
    _window: Option<JoinHandle<()>>,
}

impl Preview {
    pub fn new(enabled: bool) -> Self {
        if !enabled {
            return Self {
                sender: None,
                crop_sender: None,
                restored_sender: None,
                _window: None,
            };
        }

        let (sender, receiver) = sync_channel::<Shot>(2);
        let (crop_sender, crop_receiver) = sync_channel::<Crop>(2);
        let (restored_sender, restored_receiver) = sync_channel::<Crop>(2);
        let window = std::thread::Builder::new()
            .name("preview-window".into())
            .spawn(move || run_window(receiver, crop_receiver, restored_receiver))
            .expect("failed to spawn preview window");

        Self {
            sender: Some(sender),
            crop_sender: Some(crop_sender),
            restored_sender: Some(restored_sender),
            _window: Some(window),
        }
    }

    // Отправить кадр и области в окно, рисует уже поток окна
    pub fn show(&self, frame: &Frame, regions: &[Region]) {
        let Some(sender) = &self.sender else {
            return;
        };

        let w = frame.width as usize;
        let h = frame.height as usize;
        if w == 0 || h == 0 {
            return;
        }

        match sender.try_send(Shot {
            w,
            h,
            gray: to_gray(frame),
            regions: regions.to_vec(),
        }) {
            Ok(()) | Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => {}
        }
    }

    // Отправить в окно область «до восстановления» (левая врезка)
    pub fn show_crop(&self, crop: &Frame) {
        send_crop(self.crop_sender.as_ref(), crop);
    }

    // Отправить в окно область «после восстановления» (правая врезка)
    pub fn show_restored(&self, crop: &Frame) {
        send_crop(self.restored_sender.as_ref(), crop);
    }
}

// Общая отправка области во врезку, старую при заполнении канала отбрасываем
fn send_crop(sender: Option<&SyncSender<Crop>>, crop: &Frame) {
    let Some(sender) = sender else {
        return;
    };

    let w = crop.width as usize;
    let h = crop.height as usize;
    if w == 0 || h == 0 {
        return;
    }

    match sender.try_send(Crop {
        w,
        h,
        gray: to_gray(crop),
    }) {
        Ok(()) | Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => {}
    }
}

impl Default for Preview {
    fn default() -> Self {
        Self::new(true)
    }
}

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

// Две врезки в правом нижнем углу: слева до восстановления, справа после
