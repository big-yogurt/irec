//! Клиент смежной системы восстановления: gRPC-вызов,
//! предельное время ожидания, привязка ответа по идентификатору запроса
//!.
mod client;
mod png_frame;
pub mod proto;
mod transport;

pub use client::{RestoreClient, RestoreFailure};
