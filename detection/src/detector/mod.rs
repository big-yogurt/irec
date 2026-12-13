//! Детекция: исполнение ONNX-модели семейства YOLO26-pose,
//! проверка выходного тензора, кандидаты с четырьмя углами.
mod detect;
mod input;
mod output;

pub use detect::{Detector, accel_providers};
mod runtime;
pub use runtime::ModelRuntime;

pub(crate) use runtime::PublishError;
