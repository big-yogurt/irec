//! Репозиторий журнала обработки: PostgreSQL (схема vision)
//! и локальный дисковый журнал при недоступности БД.
//!
//! Запись идемпотентна: идентификатор события назначается до записи,
//! повторная доставка не создаёт дублей (ON CONFLICT DO NOTHING).

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use sqlx::postgres::PgPoolOptions;
use sqlx::{PgConnection, PgPool, query};

use super::journal::{DiskJournal, JournalEntry};
use super::model::{DecodeAttempt, ScanEvent};
use super::{DiagnosticRecord, DiagnosticStore};
use crate::config::DiagnosticConfig;

/// Репозиторий журнала. При недоступности БД события копятся
/// в локальном журнале и повторяются при восстановлении связи.
#[derive(Clone)]
pub struct Repository {
    pool: Option<PgPool>,
    pub(super) journal: Arc<Mutex<DiskJournal>>,
    diagnostics: Arc<DiagnosticStore>,
}

impl Repository {
    /// Keep a reconnecting pool even when PostgreSQL is unavailable at startup.
    pub async fn connect(url: &str, data_dir: impl Into<PathBuf>) -> Self {
        Self::connect_with_diagnostics(url, data_dir, DiagnosticConfig::default()).await
    }

    pub async fn connect_with_diagnostics(
        url: &str,
        data_dir: impl Into<PathBuf>,
        diagnostic_policy: DiagnosticConfig,
    ) -> Self {
        let data_dir = data_dir.into();
        let pool = PgPoolOptions::new()
            .max_connections(8)
            .acquire_timeout(std::time::Duration::from_secs(2))
            .after_connect(|connection, _| {
                Box::pin(async move {
                    query("SET search_path TO vision, public")
                        .execute(connection)
                        .await?;
                    Ok(())
                })
            })
            .connect_lazy(url)
            .map_err(|error| tracing::warn!(%error, "invalid database configuration"))
            .ok();
        Self {
            pool,
            diagnostics: Arc::new(DiagnosticStore::new(&data_dir, diagnostic_policy)),
            journal: Arc::new(Mutex::new(DiskJournal::new(data_dir, 100_000))),
        }
    }

    pub fn allocate_event_id() -> i64 {
        next_event_id()
    }

    pub async fn record_event(&self, event: &mut ScanEvent) -> Result<(), String> {
        self.record_processing(event, None, Vec::new()).await
    }

    /// Store the event and attempts together, preserving their IDs on replay.
    pub async fn record_processing(
        &self,
        event: &mut ScanEvent,
        camera: Option<(&str, &str)>,
        attempts: Vec<DecodeAttempt>,
    ) -> Result<(), String> {
        self.record_processing_with_diagnostic(event, camera, attempts, None)
            .await
    }

    pub fn diagnostics(&self) -> Arc<DiagnosticStore> {
        self.diagnostics.clone()
    }

    pub async fn record_processing_with_diagnostic(
        &self,
        event: &mut ScanEvent,
        camera: Option<(&str, &str)>,
        mut attempts: Vec<DecodeAttempt>,
        diagnostic: Option<DiagnosticRecord>,
    ) -> Result<(), String> {
        let id = *event.id.get_or_insert_with(next_event_id);
        for attempt in &mut attempts {
            attempt.event_id = id;
        }
        let entry = JournalEntry {
            event: event.clone(),
            camera: camera.map(|(external_id, kind)| (external_id.to_owned(), kind.to_owned())),
            attempts,
            diagnostic,
        };

        if let Some(pool) = &self.pool {
            match Self::insert_entry(pool, &entry).await {
                Ok(()) => return Ok(()),
                Err(error) => tracing::warn!(%error, "event insert failed, buffering to journal"),
            }
        }

        let accepted = self
            .journal
            .lock()
            .map_err(|e| e.to_string())?
            .append(&entry)
            .map_err(|e| format!("disk journal append: {e}"))?;
        if !accepted {
            return Err("журнал переполнен, новые события не принимаются".into());
        }
        Ok(())
    }

    pub async fn record_recovery_pending(
        &self,
        event: ScanEvent,
        camera_id: &str,
        kind: &str,
    ) -> Result<(), String> {
        Self::insert_entry(
            self.pool()?,
            &JournalEntry {
                event,
                camera: Some((camera_id.into(), kind.into())),
                attempts: Vec::new(),
                diagnostic: None,
            },
        )
        .await
    }

    pub async fn expire_recovery_pending(&self, older_than_secs: i64) -> Result<(), String> {
        query("UPDATE scan_events SET state='recovery_timeout', error_message='recovery interrupted'
               WHERE state='recovery_pending' AND created_at < now() - make_interval(secs => $1::float8)")
            .bind(older_than_secs as f64)
            .execute(self.pool()?).await.map_err(|error| error.to_string())?;
        Ok(())
    }

    pub async fn record_attempt(&self, attempt: &DecodeAttempt) -> Result<(), String> {
        let mut connection = self.pool()?.acquire().await.map_err(|e| e.to_string())?;
        Self::insert_attempt(&mut connection, attempt).await
    }

    async fn insert_attempt(
        connection: &mut PgConnection,
        attempt: &DecodeAttempt,
    ) -> Result<(), String> {
        query(
            "INSERT INTO decode_attempts
                (event_id, attempt_number, transform, success, duration_ms, error_message)
             VALUES ($1, $2, $3, $4, $5, $6)
             ON CONFLICT (event_id, attempt_number) DO NOTHING",
        )
        .bind(attempt.event_id)
        .bind(attempt.attempt_number)
        .bind(&attempt.transform)
        .bind(attempt.success)
        .bind(attempt.duration_ms)
        .bind(&attempt.error_message)
        .execute(connection)
        .await
        .map_err(|e| format!("decode_attempts insert: {e}"))?;
        Ok(())
    }

    pub async fn flush_journal(&self) -> Result<usize, String> {
        let pool = self.pool()?;
        let events = self
            .journal
            .lock()
            .map_err(|e| e.to_string())?
            .read_all()
            .map_err(|e| format!("journal read: {e}"))?;
        let mut sent_ids = HashSet::new();
        for entry in &events {
            match Self::insert_entry(pool, entry).await {
                Ok(()) => sent_ids.extend(entry.event.id),
                Err(error) => {
                    tracing::warn!(%error, event_id = ?entry.event.id, "journal replay failed")
                }
            }
        }
        if !sent_ids.is_empty() {
            self.journal
                .lock()
                .map_err(|e| e.to_string())?
                .remove_sent(&sent_ids)
                .map_err(|e| format!("journal rewrite: {e}"))?;
        }
        Ok(sent_ids.len())
    }

    pub(crate) fn pool(&self) -> Result<&PgPool, String> {
        self.pool
            .as_ref()
            .ok_or_else(|| "database not connected".to_string())
    }

    /// Публичный доступ к пулу для сервисов, которым нужны те же соединения.
    pub fn pool_ref(&self) -> Option<&PgPool> {
        self.pool.as_ref()
    }

    async fn insert_entry(pool: &PgPool, entry: &JournalEntry) -> Result<(), String> {
        let event = &entry.event;
        let mut transaction = pool.begin().await.map_err(|e| e.to_string())?;
        let camera_id = if let Some((external_id, kind)) = &entry.camera {
            query(
                "INSERT INTO cameras (external_id, kind, display_name)
                   VALUES ($1, $2, $1) ON CONFLICT (external_id) DO NOTHING",
            )
            .bind(external_id)
            .bind(kind)
            .execute(&mut *transaction)
            .await
            .map_err(|e| format!("camera registration: {e}"))?;
            sqlx::query_scalar("SELECT id FROM cameras WHERE external_id = $1")
                .bind(external_id)
                .fetch_one(&mut *transaction)
                .await
                .map_err(|e| format!("camera lookup: {e}"))?
        } else {
            event.camera_id
        };
        let corners_json = event
            .corners
            .as_ref()
            .map(|c| serde_json::to_value(c).unwrap_or_default());
        let encoding_str = event.code_encoding.map(|e| e.as_str().to_string());

        query(
            "INSERT INTO scan_events
                (id, camera_id, frame_index, captured_at, state, corners, code,
                 code_encoding, code_bytes, model_version, settings_version, recovery_request_id,
                 duration_ms, image_path, error_message)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15)
             ON CONFLICT (id) DO UPDATE SET
                 state=EXCLUDED.state, code=EXCLUDED.code, code_encoding=EXCLUDED.code_encoding,
                 code_bytes=EXCLUDED.code_bytes,
                 duration_ms=EXCLUDED.duration_ms, image_path=EXCLUDED.image_path,
                 error_message=EXCLUDED.error_message
             WHERE (scan_events.state = 'recovery_pending'
                    OR (scan_events.state = 'recovery_timeout' AND scan_events.error_message = 'recovery interrupted'))
             AND EXCLUDED.state <> 'recovery_pending'
             AND scan_events.recovery_request_id = EXCLUDED.recovery_request_id",
        )
        .bind(event.id)
        .bind(camera_id)
        .bind(event.frame_index)
        .bind(unix_millis_to_datetime(event.captured_at))
        .bind(event.state.as_str())
        .bind(corners_json)
        .bind(&event.code)
        .bind(encoding_str)
        .bind(event.code_bytes.as_deref())
        .bind(event.model_version)
        .bind(event.settings_version)
        .bind(&event.recovery_request_id)
        .bind(event.duration_ms)
        .bind(&event.image_path)
        .bind(&event.error_message)
        .execute(&mut *transaction)
        .await
        .map_err(|e| format!("scan_events insert: {e}"))?;

        if let Some(diagnostic) = &entry.diagnostic {
            query(
                "INSERT INTO diagnostic_files (event_id, path, checksum, retention_days)
                   VALUES ($1, $2, $3, $4) ON CONFLICT (event_id) DO NOTHING",
            )
            .bind(event.id)
            .bind(&diagnostic.path)
            .bind(&diagnostic.checksum)
            .bind(diagnostic.retention_days as i32)
            .execute(&mut *transaction)
            .await
            .map_err(|error| error.to_string())?;
        }
        for attempt in &entry.attempts {
            Self::insert_attempt(&mut transaction, attempt).await?;
        }
        transaction.commit().await.map_err(|e| e.to_string())
    }
}

fn unix_millis_to_datetime(ms: i64) -> time::OffsetDateTime {
    time::OffsetDateTime::from_unix_timestamp_nanos(ms as i128 * 1_000_000)
        .unwrap_or(time::OffsetDateTime::UNIX_EPOCH)
}

fn next_event_id() -> i64 {
    // Keep application-issued IDs separate from the positive BIGSERIAL range.
    -rand::random_range(1..=i64::MAX)
}
