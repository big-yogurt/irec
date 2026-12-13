use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use sqlx::PgPool;
use tokio::sync::Semaphore;
use uuid::Uuid;

pub struct BackupService {
    pool: PgPool,
    database_url: String,
    config: PathBuf,
    data: PathBuf,
    command: PathBuf,
    busy: Arc<Semaphore>,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct BackupRecord {
    pub id: String,
    pub state: String,
    pub artifact: Option<String>,
}

impl BackupService {
    pub fn new(pool: PgPool, database_url: String, config: PathBuf, data: PathBuf) -> Self {
        Self {
            pool,
            database_url,
            config,
            data,
            command: PathBuf::from("scripts/backup-db.sh"),
            busy: Arc::new(Semaphore::new(1)),
        }
    }

    pub async fn interrupt_existing(&self) -> Result<(), sqlx::Error> {
        let pending: Vec<Uuid> =
            sqlx::query_scalar("SELECT id FROM backup_jobs WHERE state='running'")
                .fetch_all(&self.pool)
                .await?;
        for id in pending {
            let artifact = self.completed_archive(id);
            let state = if artifact.is_some() {
                "succeeded"
            } else {
                "interrupted"
            };
            self.finish(id, state, artifact.as_deref()).await?;
        }
        Ok(())
    }

    pub async fn start(self: &Arc<Self>, owner: i64) -> Result<Option<Uuid>, sqlx::Error> {
        let Ok(slot) = self.busy.clone().try_acquire_owned() else {
            return Ok(None);
        };
        let id = Uuid::new_v4();
        sqlx::query("INSERT INTO backup_jobs (id, owner_key_id, state) VALUES ($1, $2, 'running')")
            .bind(id)
            .bind(owner)
            .execute(&self.pool)
            .await?;
        let service = self.clone();
        tokio::spawn(async move {
            let _slot = slot;
            service.run(id).await;
        });
        Ok(Some(id))
    }

    pub async fn get(&self, id: Uuid, owner: i64) -> Result<Option<BackupRecord>, sqlx::Error> {
        let job: Option<BackupRecord> = sqlx::query_as(
            "SELECT id::text,state,artifact FROM backup_jobs WHERE id=$1 AND owner_key_id=$2",
        )
        .bind(id)
        .bind(owner)
        .fetch_optional(&self.pool)
        .await?;
        let Some(mut job) = job else {
            return Ok(None);
        };
        if job.state == "running"
            && let Some(artifact) = self.completed_archive(id)
        {
            self.finish(id, "succeeded", Some(&artifact)).await?;
            job.state = "succeeded".into();
            job.artifact = Some(artifact);
        }
        Ok(Some(job))
    }

    async fn run(&self, id: Uuid) {
        let destination = self.data.join("backups");
        let mut command = tokio::process::Command::new(&self.command);
        command
            .env("DATABASE_URL", &self.database_url)
            .env("VISION_BACKUP_JOB_ID", id.to_string())
            .arg("")
            .arg(&destination)
            .arg(&self.config)
            .arg(&self.data)
            .kill_on_drop(true);
        match tokio::time::timeout(Duration::from_secs(30 * 60), command.output()).await {
            Ok(Ok(result)) if result.status.success() => {}
            Ok(Ok(result)) => tracing::warn!(%id, status = %result.status, "backup command failed"),
            Ok(Err(error)) => tracing::warn!(%id, %error, "could not run backup command"),
            Err(_) => tracing::warn!(%id, "backup command timed out"),
        }
        let artifact = self.completed_archive(id);
        let state = if artifact.is_some() {
            "succeeded"
        } else {
            "failed"
        };
        if let Err(error) = self.finish(id, state, artifact.as_deref()).await {
            tracing::error!(%id, %error, "could not record backup result");
        }
    }

    fn completed_archive(&self, id: Uuid) -> Option<String> {
        let name = format!("vision_{id}.tar.gz");
        let path = self.data.join("backups").join(&name);
        let metadata = std::fs::symlink_metadata(path).ok()?;
        (metadata.is_file() && metadata.len() > 0).then_some(name)
    }

    async fn finish(
        &self,
        id: Uuid,
        state: &str,
        artifact: Option<&str>,
    ) -> Result<(), sqlx::Error> {
        sqlx::query(
            "UPDATE backup_jobs SET state=$2, artifact=$3, finished_at=now()
             WHERE id=$1 AND state='running'",
        )
        .bind(id)
        .bind(state)
        .bind(artifact)
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}
