use sqlx::{query, query_as};

use super::admin::ModelVersion;

impl super::Repository {
    // --- Версии модели ---

    /// Зарегистрировать новую версию модели (не опубликована).
    /// Номер версии — максимум существующих плюс один.
    pub async fn register_model(
        &self,
        checksum: &str,
        file_path: &str,
        input_shape: &str,
        output_shape: &str,
    ) -> Result<i64, String> {
        let mut transaction = self
            .pool()?
            .begin()
            .await
            .map_err(|error| error.to_string())?;
        // Reserve the next revision in a separate statement so it sees the
        // previous registration after acquiring the transaction lock.
        query("SELECT pg_advisory_xact_lock(1894421336)")
            .execute(&mut *transaction)
            .await
            .map_err(|error| error.to_string())?;

        let row = query_as::<sqlx::Postgres, (i64,)>(
            "INSERT INTO model_versions (version, checksum, file_path, input_shape, output_shape)
             VALUES (
                 (SELECT COALESCE(MAX(version), 0) + 1 FROM model_versions),
                 $1, $2, $3, $4
             )
             RETURNING id",
        )
        .bind(checksum)
        .bind(file_path)
        .bind(input_shape)
        .bind(output_shape)
        .fetch_one(&mut *transaction)
        .await
        .map_err(|e| format!("model_versions insert: {e}"))?;

        transaction
            .commit()
            .await
            .map_err(|error| error.to_string())?;
        Ok(row.0)
    }

    /// Шаг 1 публикации: проверка модели (контрольная сумма, форма).
    /// Возвращает true, если модель может быть опубликована.
    pub async fn check_model_publishable(&self, model_id: i64) -> Result<bool, String> {
        let pool = self.pool()?;

        let row = query_as::<sqlx::Postgres, (bool,)>(
            "SELECT published_at IS NULL
             FROM model_versions WHERE id = $1",
        )
        .bind(model_id)
        .fetch_optional(pool)
        .await
        .map_err(|e| format!("model_versions check: {e}"))?;

        // Модель уже опубликована или не найдена — публикация невозможна.
        Ok(row.is_some_and(|(available,)| available))
    }

    /// Шаг 2 публикации: переключение новых кадров на модель.
    /// Уже начатые кадры дочитываются на прежней версии.
    pub async fn publish_model(&self, model_id: i64, key_prefix: &str) -> Result<(), String> {
        self.try_publish_model(model_id, key_prefix)
            .await
            .map(|_| ())
    }

    pub(crate) async fn try_publish_model(
        &self,
        model_id: i64,
        key_prefix: &str,
    ) -> Result<bool, String> {
        let pool = self.pool()?;

        let update = query(
            "UPDATE model_versions
             SET published_at = now(), published_by = $1
             WHERE id = $2 AND published_at IS NULL",
        )
        .bind(key_prefix)
        .bind(model_id)
        .execute(pool)
        .await
        .map_err(|e| format!("model_versions publish: {e}"))?;

        Ok(update.rows_affected() == 1)
    }

    pub async fn list_model_versions(&self) -> Result<Vec<ModelVersion>, String> {
        query_as(
            "SELECT id, version, checksum, file_path, input_shape, output_shape,
                         (EXTRACT(EPOCH FROM published_at) * 1000)::bigint AS published_at,
                         published_by
                  FROM model_versions ORDER BY version DESC",
        )
        .fetch_all(self.pool()?)
        .await
        .map_err(|e| format!("model_versions list: {e}"))
    }

    /// Order by the original timestamp before converting to API milliseconds.
    pub(crate) async fn latest_publication(&self) -> Result<Option<ModelVersion>, String> {
        query_as(
            "SELECT id, version, checksum, file_path, input_shape, output_shape,
                         (EXTRACT(EPOCH FROM published_at) * 1000)::bigint AS published_at,
                         published_by
                  FROM model_versions WHERE published_at IS NOT NULL
                  ORDER BY model_versions.published_at DESC, id DESC LIMIT 1",
        )
        .fetch_optional(self.pool()?)
        .await
        .map_err(|e| format!("model_versions active: {e}"))
    }

    pub async fn active_model_version(&self) -> Result<Option<i32>, String> {
        Ok(self.latest_publication().await?.map(|model| model.version))
    }
}
