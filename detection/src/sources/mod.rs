//! Источники кадров: адаптеры RTSP и GigE Vision.
//! Выдают Frame с временем и идентификатором камеры,
//! управляют режимами частоты обработки (холодный/горячий).
mod base;
mod gige;
mod manager;
mod rtsp;

pub use base::{CamPace, Camera, FrameReceiver, FrameSender, Stop};
pub use manager::{CamStream, Cameras, CamerasHandle};
mod control;
pub use control::{CameraControl, ControlFrame};
