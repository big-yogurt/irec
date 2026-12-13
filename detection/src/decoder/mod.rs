//! Декодирование: последовательность попыток RXing
//! и журнал их результатов.
mod decode;

pub use decode::{AttemptResult, ReadOutcome, Reader};

mod payload;
mod region;
mod transforms;
