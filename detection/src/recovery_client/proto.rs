#![allow(
    clippy::result_large_err,
    reason = "tonic generates a fixed Status error type"
)]
tonic::include_proto!("irec");
