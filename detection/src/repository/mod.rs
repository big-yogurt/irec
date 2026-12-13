//! Журнал и статистика обработки: PostgreSQL (схема vision),
//! локальный дисковый журнал при недоступности БД, отчёты.
mod admin;
mod admin_ops;
pub use admin_ops::SourceProfile;
pub(crate) use admin_ops::{SourcePatch, SourceUpdate};
mod journal;
mod model;
mod store;

pub use admin::{CameraRecord, ModelVersion, RetrainRequest};
pub use model::{
    CodeEncoding, Corners, DecodeAttempt, ScanEvent, ScanEventState, ScanFilter, StatsRow,
};
pub use store::Repository;
mod thresholds;

mod camera_control;

mod diagnostics;
pub use diagnostics::{DiagnosticRecord, DiagnosticStore};
pub use thresholds::CameraThresholdUpdate;

mod event_queries;

mod models;
mod retrain;
mod training;
pub(crate) use training::TrainingJobRow;
