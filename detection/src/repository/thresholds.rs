use crate::config::Thresholds;

use super::Repository;

const SELECT: &str =
    "SELECT confidence, sharpness, version FROM detection_thresholds WHERE singleton";

impl Repository {
    pub async fn load_thresholds(&self, defaults: Thresholds) -> Result<Thresholds, sqlx::Error> {
        let pool = self.pool_ref().ok_or(sqlx::Error::PoolClosed)?;
        sqlx::query(
            "INSERT INTO detection_thresholds (confidence, sharpness, version)
             VALUES ($1, $2, 1) ON CONFLICT (singleton) DO NOTHING",
        )
        .bind(defaults.confidence)
        .bind(defaults.sharpness)
        .execute(pool)
        .await?;
        sqlx::query_as(SELECT).fetch_one(pool).await
    }

    /// Compare versions, update the thresholds and append their audit entry atomically.
    pub async fn update_thresholds(
        &self,
        requested: Thresholds,
        key_prefix: &str,
    ) -> Result<Option<Thresholds>, sqlx::Error> {
        let pool = self.pool_ref().ok_or(sqlx::Error::PoolClosed)?;
        let mut transaction = pool.begin().await?;
        let current: Thresholds = sqlx::query_as("SELECT confidence, sharpness, version FROM detection_thresholds WHERE singleton FOR UPDATE")
            .fetch_one(&mut *transaction).await?;
        if requested.version != current.version {
            return Ok(None);
        }
        let updated: Thresholds = sqlx::query_as(
            "UPDATE detection_thresholds
             SET confidence = $1, sharpness = $2, version = version + 1
             WHERE singleton RETURNING confidence, sharpness, version",
        )
        .bind(requested.confidence)
        .bind(requested.sharpness)
        .fetch_one(&mut *transaction)
        .await?;

        sqlx::query(
            "INSERT INTO settings_audit (object, key_prefix, old_value, new_value)
             VALUES ('thresholds', $1, $2, $3)",
        )
        .bind(key_prefix)
        .bind(sqlx::types::Json(current))
        .bind(sqlx::types::Json(updated))
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(Some(updated))
    }
}

impl Repository {
    pub async fn list_camera_thresholds(&self) -> Result<Vec<(String, Thresholds)>, sqlx::Error> {
        let pool = self.pool_ref().ok_or(sqlx::Error::PoolClosed)?;
        let rows: Vec<(String, f32, f32, i32)> = sqlx::query_as(
            "SELECT c.external_id, t.confidence, t.sharpness, t.version
             FROM camera_thresholds t JOIN cameras c ON c.id=t.camera_id",
        )
        .fetch_all(pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|(id, confidence, sharpness, version)| {
                (
                    id,
                    Thresholds {
                        confidence,
                        sharpness,
                        version,
                    },
                )
            })
            .collect())
    }

    pub async fn update_camera_thresholds(
        &self,
        id: &str,
        requested: Thresholds,
        defaults: Thresholds,
        key_prefix: &str,
    ) -> Result<CameraThresholdUpdate, sqlx::Error> {
        let pool = self.pool_ref().ok_or(sqlx::Error::PoolClosed)?;
        let mut transaction = pool.begin().await?;
        let camera: Option<i64> =
            sqlx::query_scalar("SELECT id FROM cameras WHERE external_id=$1 FOR UPDATE")
                .bind(id)
                .fetch_optional(&mut *transaction)
                .await?;
        let Some(camera) = camera else {
            return Ok(CameraThresholdUpdate::Missing);
        };
        let current: Option<Thresholds> = sqlx::query_as(
            "SELECT confidence,sharpness,version FROM camera_thresholds WHERE camera_id=$1",
        )
        .bind(camera)
        .fetch_optional(&mut *transaction)
        .await?;
        let prior = current.unwrap_or(defaults);
        if prior.version != requested.version {
            return Ok(CameraThresholdUpdate::Conflict);
        }
        let updated: Thresholds = sqlx::query_as(
            "INSERT INTO camera_thresholds (camera_id, confidence, sharpness, version)
             VALUES ($1, $2, $3, $4)
             ON CONFLICT (camera_id) DO UPDATE SET confidence=EXCLUDED.confidence,
                 sharpness=EXCLUDED.sharpness, version=EXCLUDED.version
             RETURNING confidence, sharpness, version",
        )
        .bind(camera)
        .bind(requested.confidence)
        .bind(requested.sharpness)
        .bind(prior.version.saturating_add(1))
        .fetch_one(&mut *transaction)
        .await?;
        sqlx::query(
            "INSERT INTO settings_audit (object, object_id, key_prefix, old_value, new_value)
             VALUES ('camera thresholds', $1, $2, $3, $4)",
        )
        .bind(camera)
        .bind(key_prefix)
        .bind(sqlx::types::Json(prior))
        .bind(sqlx::types::Json(updated))
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(CameraThresholdUpdate::Saved(updated))
    }
}

pub enum CameraThresholdUpdate {
    Saved(Thresholds),
    Conflict,
    Missing,
}
