use crate::config::Calibration;

use super::Repository;

impl Repository {
    pub async fn ensure_camera_source(&self, id: &str, kind: &str) -> Result<(), sqlx::Error> {
        let pool = self.pool_ref().ok_or(sqlx::Error::PoolClosed)?;
        let mut tx = pool.begin().await?;
        sqlx::query(
            "INSERT INTO cameras (external_id, kind, display_name) VALUES ($1, $2, $1)
                     ON CONFLICT (external_id) DO NOTHING",
        )
        .bind(id)
        .bind(kind)
        .execute(&mut *tx)
        .await?;
        if kind == "demo" {
            let camera_id: i64 = sqlx::query_scalar("SELECT id FROM cameras WHERE external_id=$1")
                .bind(id)
                .fetch_one(&mut *tx)
                .await?;
            sqlx::query(
                "INSERT INTO camera_sources (camera_id, address) VALUES ($1, 'demo')
                         ON CONFLICT (camera_id) DO NOTHING",
            )
            .bind(camera_id)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    pub async fn record_camera_health_by_external_id(
        &self,
        id: &str,
        reachable: bool,
        reason: Option<&str>,
    ) -> Result<(), sqlx::Error> {
        let pool = self.pool_ref().ok_or(sqlx::Error::PoolClosed)?;
        sqlx::query(
            "INSERT INTO camera_health (camera_id, checked_at, reachable, reason)
                     SELECT id, now(), $2, $3 FROM cameras WHERE external_id=$1",
        )
        .bind(id)
        .bind(reachable)
        .bind(reason)
        .execute(pool)
        .await?;
        Ok(())
    }

    pub async fn calibrate_camera(
        &self,
        id: &str,
        calibration: Calibration,
        key_prefix: &str,
    ) -> Result<bool, sqlx::Error> {
        let pool = self.pool_ref().ok_or(sqlx::Error::PoolClosed)?;
        let mut transaction = pool.begin().await?;
        let existing: Option<(i64, serde_json::Value)> =
            sqlx::query_as("SELECT id, calibration FROM cameras WHERE external_id=$1 FOR UPDATE")
                .bind(id)
                .fetch_optional(&mut *transaction)
                .await?;
        let Some((id, old_value)) = existing else {
            return Ok(false);
        };
        let new_value = serde_json::to_value(calibration).expect("calibration is serializable");
        sqlx::query(
            "UPDATE cameras SET calibration=$2, active=TRUE, updated_at=now(),
                       settings_version=settings_version+1 WHERE id=$1",
        )
        .bind(id)
        .bind(&new_value)
        .execute(&mut *transaction)
        .await?;
        sqlx::query(
            "INSERT INTO settings_audit (object, object_id, key_prefix, old_value, new_value)
                     VALUES ('camera calibration', $1, $2, $3, $4)",
        )
        .bind(id)
        .bind(key_prefix)
        .bind(old_value)
        .bind(new_value)
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(true)
    }
}
