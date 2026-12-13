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
            ),
        >(
            "SELECT id, external_id, kind, display_name, part_type,
                    calibration, settings_version, active
             FROM cameras
             ORDER BY external_id",
        )
        .fetch_all(pool)
        .await
        .map_err(|e| format!("cameras list: {e}"))?;

        Ok(rows
            .into_iter()
            .map(
                |(id, ext, kind, name, part, calib, ver, active)| CameraRecord {
                    id,
                    external_id: ext,
                    kind,
                    display_name: name,
                    part_type: part,
                    calibration: calib,
                    settings_version: ver,
                    active,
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

    pub async fn source_addresses(&self) -> Result<Vec<(String, String, String)>, sqlx::Error> {
        query_as(
            "SELECT c.external_id,c.kind,s.address FROM camera_sources s
                  JOIN cameras c ON c.id=s.camera_id WHERE c.active",
        )
        .fetch_all(self.pool_ref().ok_or(sqlx::Error::PoolClosed)?)
        .await
    }
}
