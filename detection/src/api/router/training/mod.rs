mod cancel_job;
mod create_dataset;
mod create_job;
mod get_job;
mod list_datasets;
mod list_jobs;
mod publish_job;
mod restart_job;

use crate::repository::TrainingJobRow;
use serde_json::{Value, json};

pub(super) use cancel_job::cancel_job;
pub(super) use create_dataset::create_dataset;
pub(super) use create_job::create_job;
pub(super) use get_job::get_job;
pub(super) use list_datasets::list_datasets;
pub(super) use list_jobs::list_jobs;
pub(super) use publish_job::publish_job;
pub(super) use restart_job::restart_job;

pub(super) fn job_json(row: &TrainingJobRow) -> Value {
    json!({
        "id": row.id,
        "owner_key_id": row.owner_key_id,
        "retrain_request_id": row.retrain_request_id,
        "target": row.target,
        "mode": row.mode,
        "state": row.state,
        "dataset_id": row.dataset_id,
        "epoch": row.epoch,
        "epochs": row.epochs,
        "metrics": row.metrics,
        "log": row.log_text.chars().rev().take(4000).collect::<String>().chars().rev().collect::<String>(),
        "artifact": row.artifact_rel,
        "onnx_sha256": row.onnx_sha256,
        "error": row.error_message,
        "cancel_requested": row.cancel_requested,
    })
}
