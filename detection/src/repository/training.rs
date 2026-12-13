use serde_json::Value;
use sqlx::FromRow;

#[derive(Debug, Clone, FromRow)]
pub(crate) struct TrainingJobRow {
    pub id: i64,
    pub owner_key_id: i64,
    pub retrain_request_id: Option<i64>,
    pub target: String,
    pub mode: String,
    pub state: String,
    pub dataset_id: String,
    pub params: Value,
    pub epoch: Option<i32>,
    pub epochs: i32,
    pub metrics: Value,
    pub log_text: String,
    pub artifact_rel: Option<String>,
    pub onnx_sha256: Option<String>,
    pub error_message: Option<String>,
    pub cancel_requested: bool,
}

impl super::Repository {
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn insert_dataset(
        &self,
        id: &str,
        owner_key_id: i64,
        target: &str,
        label: &str,
        root_rel: &str,
        example_count: i32,
        rejected: &Value,
        content_sha256: &str,
    ) -> Result<(), String> {
        sqlx::query(
            "INSERT INTO training_datasets
                (id, owner_key_id, target, label, root_rel, example_count, rejected, content_sha256)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8)",
        )
        .bind(id)
        .bind(owner_key_id)
        .bind(target)
        .bind(label)
        .bind(root_rel)
        .bind(example_count)
        .bind(rejected)
        .bind(content_sha256)
        .execute(self.pool()?)
        .await
        .map_err(|error| error.to_string())?;
        Ok(())
    }

    pub(crate) async fn dataset_root(
        &self,
        id: &str,
    ) -> Result<Option<(String, String, i64)>, String> {
        sqlx::query_as("SELECT target, root_rel, owner_key_id FROM training_datasets WHERE id=$1")
            .bind(id)
            .fetch_optional(self.pool()?)
            .await
            .map_err(|error| error.to_string())
    }

    pub(crate) async fn list_datasets(&self, owner: Option<i64>) -> Result<Vec<Value>, String> {
        let rows = sqlx::query_as::<_, (String, String, String, i32, Value, String)>(
            "SELECT id, target, label, example_count, rejected, content_sha256
             FROM training_datasets
             WHERE ($1::bigint IS NULL OR owner_key_id=$1)
             ORDER BY created_at DESC, id
             LIMIT 200",
        )
        .bind(owner)
        .fetch_all(self.pool()?)
        .await
        .map_err(|error| error.to_string())?;
        Ok(rows
            .into_iter()
            .map(|(id, target, label, examples, rejected, sha)| {
                serde_json::json!({
                    "id": id,
                    "target": target,
                    "label": label,
                    "example_count": examples,
                    "rejected": rejected,
                    "content_sha256": sha,
                })
            })
            .collect())
    }

    pub(crate) async fn active_training(
        &self,
        owner_key_id: i64,
        dataset_id: &str,
        target: &str,
        mode: &str,
    ) -> Result<Option<i64>, String> {
        sqlx::query_scalar(
            "SELECT id FROM training_jobs
             WHERE owner_key_id=$1 AND dataset_id=$2 AND target=$3 AND mode=$4
               AND state IN ('queued','training','validating','exporting','inference')
             LIMIT 1",
        )
        .bind(owner_key_id)
        .bind(dataset_id)
        .bind(target)
        .bind(mode)
        .fetch_optional(self.pool()?)
        .await
        .map_err(|error| error.to_string())
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn insert_job(
        &self,
        owner_key_id: i64,
        retrain_request_id: Option<i64>,
        target: &str,
        mode: &str,
        dataset_id: &str,
        params: &Value,
        epochs: i32,
    ) -> Result<i64, String> {
        sqlx::query_scalar(
            "INSERT INTO training_jobs
                (owner_key_id, retrain_request_id, target, mode, state, dataset_id, params, epochs)
             VALUES ($1,$2,$3,$4,'queued',$5,$6,$7)
             RETURNING id",
        )
        .bind(owner_key_id)
        .bind(retrain_request_id)
        .bind(target)
        .bind(mode)
        .bind(dataset_id)
        .bind(params)
        .bind(epochs)
        .fetch_one(self.pool()?)
        .await
        .map_err(|error| error.to_string())
    }

    pub(crate) async fn list_jobs(
        &self,
        owner: Option<i64>,
        prefix: &str,
    ) -> Result<Vec<TrainingJobRow>, String> {
        sqlx::query_as(
            "SELECT id, owner_key_id, retrain_request_id, target, mode, state, dataset_id,
                    params, epoch, epochs, metrics, log_text, artifact_rel, onnx_sha256,
                    error_message, cancel_requested
             FROM training_jobs
             WHERE ($1::bigint IS NULL OR owner_key_id=$1
                    OR retrain_request_id IN (
                        SELECT id FROM retrain_requests WHERE requested_by=$2
                    ))
             ORDER BY id DESC
             LIMIT 200",
        )
        .bind(owner)
        .bind(prefix)
        .fetch_all(self.pool()?)
        .await
        .map_err(|error| error.to_string())
    }

    pub(crate) async fn latest_ready_job(
        &self,
        target: &str,
    ) -> Result<Option<TrainingJobRow>, String> {
        sqlx::query_as(
            "SELECT id, owner_key_id, retrain_request_id, target, mode, state, dataset_id,
                    params, epoch, epochs, metrics, log_text, artifact_rel, onnx_sha256,
                    error_message, cancel_requested
             FROM training_jobs
             WHERE target=$1 AND state='ready' AND artifact_rel IS NOT NULL
             ORDER BY id DESC
             LIMIT 1",
        )
        .bind(target)
        .fetch_optional(self.pool()?)
        .await
        .map_err(|error| error.to_string())
    }

    pub(crate) async fn training_job(&self, id: i64) -> Result<Option<TrainingJobRow>, String> {
        sqlx::query_as(
            "SELECT id, owner_key_id, retrain_request_id, target, mode, state, dataset_id,
                    params, epoch, epochs, metrics, log_text, artifact_rel, onnx_sha256,
                    error_message, cancel_requested
             FROM training_jobs WHERE id=$1",
        )
        .bind(id)
        .fetch_optional(self.pool()?)
        .await
        .map_err(|error| error.to_string())
    }

    pub(crate) async fn claim_training_job(&self) -> Result<Option<TrainingJobRow>, String> {
        let mut tx = self
            .pool()?
            .begin()
            .await
            .map_err(|error| error.to_string())?;
        let row = sqlx::query_as::<_, TrainingJobRow>(
            "UPDATE training_jobs SET state='training', started_at=COALESCE(started_at, now()), updated_at=now()
             WHERE id = (
                 SELECT id FROM training_jobs
                 WHERE state='queued' AND NOT cancel_requested
                 ORDER BY id
                 FOR UPDATE SKIP LOCKED
                 LIMIT 1
             )
             RETURNING id, owner_key_id, retrain_request_id, target, mode, state, dataset_id,
                       params, epoch, epochs, metrics, log_text, artifact_rel, onnx_sha256,
                       error_message, cancel_requested",
        )
        .fetch_optional(&mut *tx)
        .await
        .map_err(|error| error.to_string())?;
        tx.commit().await.map_err(|error| error.to_string())?;
        Ok(row)
    }

    pub(crate) async fn training_progress(
        &self,
        id: i64,
        state: &str,
        epoch: Option<i32>,
        metrics: &Value,
        log_line: &str,
    ) -> Result<bool, String> {
        let cancelled = sqlx::query_scalar::<_, bool>(
            "UPDATE training_jobs
             SET state=$2, epoch=COALESCE($3, epoch), metrics=metrics || $4,
                 log_text=right(log_text || $5, 16000), updated_at=now()
             WHERE id=$1 AND state NOT IN ('ready','failed','cancelled','interrupted')
             RETURNING cancel_requested",
        )
        .bind(id)
        .bind(state)
        .bind(epoch)
        .bind(metrics)
        .bind(log_line)
        .fetch_optional(self.pool()?)
        .await
        .map_err(|error| error.to_string())?;
        Ok(cancelled.unwrap_or(true))
    }

    pub(crate) async fn finish_training(
        &self,
        id: i64,
        state: &str,
        error_message: Option<&str>,
        artifact_rel: Option<&str>,
        onnx_sha256: Option<&str>,
        metrics: &Value,
    ) -> Result<(), String> {
        sqlx::query(
            "UPDATE training_jobs
             SET state=$2, error_message=$3, artifact_rel=$4, onnx_sha256=$5,
                 metrics=metrics || $6, finished_at=now(), updated_at=now()
             WHERE id=$1 AND state NOT IN ('ready','failed','cancelled','interrupted')",
        )
        .bind(id)
        .bind(state)
        .bind(error_message)
        .bind(artifact_rel)
        .bind(onnx_sha256)
        .bind(metrics)
        .execute(self.pool()?)
        .await
        .map_err(|error| error.to_string())?;
        Ok(())
    }

    pub(crate) async fn request_cancel(&self, id: i64, owner: Option<i64>) -> Result<bool, String> {
        let changed = sqlx::query(
            "UPDATE training_jobs SET cancel_requested=true, updated_at=now(),
                 state=CASE WHEN state='queued' THEN 'cancelled' ELSE state END,
                 finished_at=CASE WHEN state='queued' THEN now() ELSE finished_at END,
                 error_message=CASE WHEN state='queued' THEN 'остановлено до старта' ELSE error_message END
             WHERE id=$1 AND ($2::bigint IS NULL OR owner_key_id=$2)
               AND state IN ('queued','training','validating','exporting','inference')",
        )
        .bind(id)
        .bind(owner)
        .execute(self.pool()?)
        .await
        .map_err(|error| error.to_string())?;
        Ok(changed.rows_affected() == 1)
    }

    pub(crate) async fn requeue_training(&self, id: i64) -> Result<bool, String> {
        let changed = sqlx::query(
            "UPDATE training_jobs
             SET state='queued', cancel_requested=false, error_message=NULL,
                 finished_at=NULL, updated_at=now()
             WHERE id=$1 AND state IN ('interrupted','failed','cancelled')",
        )
        .bind(id)
        .execute(self.pool()?)
        .await
        .map_err(|error| error.to_string())?;
        Ok(changed.rows_affected() == 1)
    }

    pub async fn interrupt_running_training(&self) -> Result<(), String> {
        sqlx::query(
            "UPDATE training_jobs
             SET state='interrupted', error_message='сервер остановил выполнение',
                 finished_at=now(), updated_at=now()
             WHERE state IN ('training','validating','exporting','inference')",
        )
        .execute(self.pool()?)
        .await
        .map_err(|error| error.to_string())?;
        Ok(())
    }

    pub(crate) async fn retrain_owner(&self, id: i64) -> Result<Option<String>, String> {
        sqlx::query_scalar("SELECT requested_by FROM retrain_requests WHERE id=$1")
            .bind(id)
            .fetch_optional(self.pool()?)
            .await
            .map_err(|error| error.to_string())
    }
}
