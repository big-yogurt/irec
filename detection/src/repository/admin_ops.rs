//! Административные операции репозитория: камеры, версии модели,
//! запросы на дообучение, состояние камер, аудит настроек.

use sqlx::{query, query_as};

use super::admin::CameraRecord;

impl super::Repository {
    // --- Камеры ---

    /// Зарегистрировать или обновить камеру (upsert по external_id).
    pub async fn upsert_camera(
        &self,
        external_id: &str,
        kind: &str,
        display_name: &str,
        part_type: &str,
    ) -> Result<i64, String> {
        self.upsert_camera_by(external_id, kind, display_name, part_type, None)
            .await
    }

    pub(crate) async fn upsert_camera_by(
        &self,
        external_id: &str,
        kind: &str,
        display_name: &str,
        part_type: &str,
        prefix: Option<&str>,
    ) -> Result<i64, String> {
        let mut tx = self.pool()?.begin().await.map_err(|e| e.to_string())?;
        let old = camera_snapshot(&mut tx, external_id).await?;
        let row = query_as::<sqlx::Postgres, (i64,)>(
            "INSERT INTO cameras (external_id, kind, display_name, part_type)
             VALUES ($1, $2, $3, $4)
             ON CONFLICT (external_id) DO UPDATE SET
                 display_name = EXCLUDED.display_name,
                 part_type = EXCLUDED.part_type,
                 updated_at = now()
             RETURNING id",
        )
        .bind(external_id)
        .bind(kind)
        .bind(display_name)
        .bind(part_type)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| format!("cameras upsert: {e}"))?;
        audit_camera(&mut tx, external_id, prefix, old).await?;
        tx.commit().await.map_err(|e| e.to_string())?;

        Ok(row.0)
    }

    /// Список камер.
    pub async fn list_cameras(&self) -> Result<Vec<CameraRecord>, String> {
        let pool = self.pool()?;

        let rows = query_as::<
            sqlx::Postgres,
            (
                i64,
                String,
                String,
                String,
                String,
                serde_json::Value,
                i32,
                bool,
                Option<String>,
                Option<i32>,
                Option<f64>,
                Option<f64>,
            ),
        >(
            "SELECT c.id, c.external_id, c.kind, c.display_name, c.part_type,
                    c.calibration, c.settings_version, c.active,
                    s.address, s.revision, s.process_fps, s.stream_fps
             FROM cameras c
             LEFT JOIN camera_sources s ON s.camera_id = c.id
             ORDER BY c.external_id",
        )
        .fetch_all(pool)
        .await
        .map_err(|e| format!("cameras list: {e}"))?;

        Ok(rows
            .into_iter()
            .map(
                |(
                    id,
                    ext,
                    kind,
                    name,
                    part,
                    calib,
                    ver,
                    active,
                    address,
                    revision,
                    process_fps,
                    stream_fps,
                )| {
                    let address = address
                        .as_deref()
                        .map(|value| crate::config::public_address(&kind, value));
                    CameraRecord {
                        id,
                        external_id: ext,
                        kind,
                        display_name: name,
                        part_type: part,
                        calibration: calib,
                        settings_version: ver,
                        active,
                        address,
                        revision,
                        process_fps,
                        stream_fps,
                    }
                },
            )
            .collect())
    }

    /// Деактивировать камеру. Камеру с журналом удалить нельзя,
    /// поэтому удаление реализовано как деактивация.
    pub async fn deactivate_camera(&self, external_id: &str) -> Result<(), String> {
        self.deactivate_camera_by(external_id, None).await
    }

    pub(crate) async fn deactivate_camera_by(
        &self,
        external_id: &str,
        prefix: Option<&str>,
    ) -> Result<(), String> {
        let mut tx = self.pool()?.begin().await.map_err(|e| e.to_string())?;
        let old = camera_snapshot(&mut tx, external_id).await?;
        query("UPDATE cameras SET active = FALSE, updated_at = now() WHERE external_id = $1")
            .bind(external_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| format!("cameras deactivate: {e}"))?;
        audit_camera(&mut tx, external_id, prefix, old).await?;
        tx.commit().await.map_err(|e| e.to_string())?;

        Ok(())
    }

    // --- Состояние камер ---

    /// Записать результат проверки доступности камеры.
    pub async fn record_camera_health(
        &self,
        camera_id: i64,
        reachable: bool,
        reason: Option<&str>,
    ) -> Result<(), String> {
        let pool = self.pool()?;

        query(
            "INSERT INTO camera_health (camera_id, checked_at, reachable, reason)
             VALUES ($1, now(), $2, $3)
             ON CONFLICT (camera_id, checked_at) DO NOTHING",
        )
        .bind(camera_id)
        .bind(reachable)
        .bind(reason)
        .execute(pool)
        .await
        .map_err(|e| format!("camera_health insert: {e}"))?;

        Ok(())
    }

    // --- Аудит настроек ---

    /// Записать изменение настроек в аудит. Запись в той же транзакции,
    /// что и изменение.
    pub async fn audit_setting_change(
        &self,
        object: &str,
        object_id: Option<i64>,
        key_prefix: Option<&str>,
        old_value: &serde_json::Value,
        new_value: &serde_json::Value,
    ) -> Result<(), String> {
        let pool = self.pool()?;

        query(
            "INSERT INTO settings_audit (object, object_id, key_prefix, old_value, new_value)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(object)
        .bind(object_id)
        .bind(key_prefix)
        .bind(old_value)
        .bind(new_value)
        .execute(pool)
        .await
        .map_err(|e| format!("settings_audit insert: {e}"))?;

        Ok(())
    }
}

async fn camera_snapshot(
    connection: &mut sqlx::PgConnection,
    external_id: &str,
) -> Result<serde_json::Value, String> {
    // Serialize creation too, when there is no camera row to lock yet.
    query("SELECT pg_advisory_xact_lock(1742, hashtext($1))")
        .bind(external_id)
        .execute(&mut *connection)
        .await
        .map_err(|e| e.to_string())?;
    sqlx::query_scalar("SELECT to_jsonb(v) FROM
        (SELECT external_id, kind, display_name, part_type, active FROM cameras WHERE external_id=$1 FOR UPDATE) v")
        .bind(external_id).fetch_optional(connection).await
        .map(|value| value.unwrap_or(serde_json::Value::Null)).map_err(|e| e.to_string())
}

async fn audit_camera(
    connection: &mut sqlx::PgConnection,
    external_id: &str,
    prefix: Option<&str>,
    old: serde_json::Value,
) -> Result<(), String> {
    let current = camera_snapshot(connection, external_id).await?;
    if current != old {
        query(
            "INSERT INTO settings_audit (object, object_id, key_prefix, old_value, new_value)
               SELECT 'camera', id, $2, $3, $4 FROM cameras WHERE external_id=$1",
        )
        .bind(external_id)
        .bind(prefix)
        .bind(old)
        .bind(current)
        .execute(connection)
        .await
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

impl super::Repository {
    pub(crate) async fn register_source(
        &self,
        external_id: &str,
        kind: &str,
        name: &str,
        part: &str,
        address: &str,
        prefix: &str,
    ) -> Result<Option<i64>, sqlx::Error> {
        let pool = self.pool_ref().ok_or(sqlx::Error::PoolClosed)?;
        let mut tx = pool.begin().await?;
        let id: Option<i64> = sqlx::query_scalar(
            "INSERT INTO cameras(external_id,kind,display_name,part_type)
             VALUES ($1,$2,$3,$4) ON CONFLICT DO NOTHING RETURNING id",
        )
        .bind(external_id)
        .bind(kind)
        .bind(name)
        .bind(part)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(id) = id {
            query("INSERT INTO camera_sources(camera_id,address) VALUES($1,$2)")
                .bind(id)
                .bind(address)
                .execute(&mut *tx)
                .await?;
            query(
                "INSERT INTO settings_audit(object,object_id,key_prefix,old_value,new_value)
                   SELECT 'camera',id,$2,'null',jsonb_build_object('external_id',external_id,
                   'kind',kind,'display_name',display_name,'part_type',part_type,'active',active)
                   FROM cameras WHERE id=$1",
            )
            .bind(id)
            .bind(prefix)
            .execute(&mut *tx)
            .await?;
            tx.commit().await?;
        }
        Ok(id)
    }

    pub async fn source_addresses(&self) -> Result<Vec<SourceProfile>, sqlx::Error> {
        query_as(
            "SELECT c.external_id AS id,c.kind,s.address,s.revision,s.process_fps,s.stream_fps
             FROM camera_sources s
             JOIN cameras c ON c.id=s.camera_id WHERE c.active",
        )
        .fetch_all(self.pool_ref().ok_or(sqlx::Error::PoolClosed)?)
        .await
    }

    pub(crate) async fn update_source(
        &self,
        external_id: &str,
        patch: &SourcePatch,
        prefix: &str,
    ) -> Result<SourceUpdate, String> {
        let pool = self
            .pool_ref()
            .ok_or_else(|| "база данных недоступна".to_string())?;
        let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
        let current = sqlx::query_as::<
            _,
            (
                i64,
                String,
                String,
                i32,
                Option<f64>,
                Option<f64>,
                serde_json::Value,
            ),
        >(
            "SELECT c.id, c.kind, s.address, s.revision, s.process_fps, s.stream_fps, c.calibration
             FROM cameras c
             JOIN camera_sources s ON s.camera_id = c.id
             WHERE c.external_id = $1 AND c.active
             FOR UPDATE OF c, s",
        )
        .bind(external_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
        let Some((id, kind, address, revision, process_fps, stream_fps, _)) = current else {
            return Ok(SourceUpdate::Missing);
        };
        if revision != patch.expected_revision {
            return Ok(SourceUpdate::Conflict { revision });
        }
        let old_address = address.clone();
        let Some(plan) = crate::config::plan_source_change(
            &kind,
            &address,
            process_fps,
            stream_fps,
            patch.address.as_deref(),
            patch.process_fps,
            patch.stream_fps,
        ) else {
            return Ok(SourceUpdate::Invalid);
        };
        if let Some(name) = patch.display_name.as_deref() {
            sqlx::query("UPDATE cameras SET display_name=$2 WHERE id=$1")
                .bind(id)
                .bind(name)
                .execute(&mut *tx)
                .await
                .map_err(|e| e.to_string())?;
        }
        if plan.calibration_reset {
            sqlx::query("UPDATE cameras SET calibration='{}'::jsonb, settings_version=settings_version+1 WHERE id=$1")
                .bind(id)
                .execute(&mut *tx)
                .await
                .map_err(|e| e.to_string())?;
        }
        let saved = sqlx::query_as::<_, (i32, String, Option<f64>, Option<f64>)>(
            "UPDATE camera_sources
             SET address=$2, process_fps=$3, stream_fps=$4, revision=revision+1
             WHERE camera_id=$1 AND revision=$5
             RETURNING revision, address, process_fps, stream_fps",
        )
        .bind(id)
        .bind(&plan.address)
        .bind(plan.process_fps)
        .bind(plan.stream_fps)
        .bind(revision)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
        let Some((revision, address, process_fps, stream_fps)) = saved else {
            return Ok(SourceUpdate::Conflict { revision });
        };
        sqlx::query(
            "INSERT INTO settings_audit (object, object_id, key_prefix, old_value, new_value)
             VALUES ('camera', $1, $2, $3, $4)",
        )
        .bind(id)
        .bind(prefix)
        .bind(serde_json::json!({"address": crate::config::public_address(&kind, &old_address)}))
        .bind(serde_json::json!({
            "address": crate::config::public_address(&kind, &address),
            "revision": revision,
            "process_fps": process_fps,
            "stream_fps": stream_fps,
            "calibration_reset": plan.calibration_reset,
        }))
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
        tx.commit().await.map_err(|e| e.to_string())?;
        Ok(SourceUpdate::Saved {
            id,
            revision,
            address: crate::config::public_address(&kind, &address),
            process_fps,
            stream_fps,
            calibration_reset: plan.calibration_reset,
            kind,
        })
    }
}

/// Строка активного источника для горячего перезапуска чтения.
#[derive(Debug, sqlx::FromRow)]
pub struct SourceProfile {
    pub id: String,
    pub kind: String,
    pub address: String,
    pub revision: i32,
    pub process_fps: Option<f64>,
    pub stream_fps: Option<f64>,
}

pub(crate) struct SourcePatch {
    pub expected_revision: i32,
    pub address: Option<String>,
    pub process_fps: Option<f64>,
    pub stream_fps: Option<f64>,
    pub display_name: Option<String>,
}

pub(crate) enum SourceUpdate {
    Saved {
        id: i64,
        revision: i32,
        address: String,
        process_fps: Option<f64>,
        stream_fps: Option<f64>,
        calibration_reset: bool,
        kind: String,
    },
    Missing,
    Conflict {
        revision: i32,
    },
    Invalid,
}
