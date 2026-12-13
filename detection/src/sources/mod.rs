//! Источники кадров: адаптеры RTSP, USB и GigE Vision.
//! Выдают Frame с временем и идентификатором камеры,
//! управляют режимами частоты обработки (холодный/горячий).
mod base;
mod demo;
mod gige;
mod manager;
mod rtsp;

pub use base::{CamPace, Camera, FrameReceiver, FrameSender, Stop};
pub use manager::{CamStream, Cameras, CamerasHandle};
mod control;
pub use control::{CameraControl, ControlFrame};
mod usb;
pub use usb::usb_devices;
mod usb_modes;
pub(crate) use control::monitor::{Candidate, Snapshot, Timings};
pub use usb_modes::usb_modes;
