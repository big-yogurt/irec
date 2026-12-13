use sqlx::query_as;

use super::admin::RetrainRequest;

impl super::Repository {
    // --- Запросы на дообучение ---

    /// Создать запрос на дообучение. Не запускает обучение в сервисе.
    pub async fn create_retrain_request(
        &self,
        event_ids: &[i64],
        requested_by: &str,
        comment: &str,
    ) -> Result<i64, String> {
        self.create_retrain_in_scope(event_ids, requested_by, comment, None)
            .await?
            .ok_or_else(|| "one or more training events are unavailable".into())
    }

    pub async fn create_retrain_in_scope(
        &self,
        event_ids: &[i64],
        requested_by: &str,
        comment: &str,
        cameras: Option<&[String]>,
    ) -> Result<Option<i64>, String> {
        let unique: std::collections::BTreeSet<i64> = event_ids.iter().copied().collect();
        let event_ids: Vec<i64> = unique.into_iter().collect();
        if event_ids.is_empty() {
            return Ok(None);
        }

        let mut transaction = self
            .pool()?
            .begin()
            .await
            .map_err(|error| error.to_string())?;
        let visible: Vec<i64> = sqlx::query_scalar(
            "SELECT e.id FROM scan_events e JOIN cameras c ON c.id=e.camera_id
             WHERE e.id=ANY($1) AND ($2::text[] IS NULL OR c.external_id=ANY($2))
             ORDER BY e.id FOR SHARE OF e",
        )
        .bind(&event_ids)
        .bind(cameras)
        .fetch_all(&mut *transaction)
        .await
        .map_err(|error| error.to_string())?;
        if visible != event_ids {
            return Ok(None);
        }

        let id = sqlx::query_scalar(
            "INSERT INTO retrain_requests (event_ids, requested_by, comment) VALUES ($1, $2, $3)
             RETURNING id",
        )
        .bind(event_ids)
        .bind(requested_by)
        .bind(comment)
        .fetch_one(&mut *transaction)
        .await
        .map_err(|error| error.to_string())?;
        transaction
            .commit()
            .await
            .map_err(|error| error.to_string())?;
        Ok(Some(id))
    }

    /// Список запросов на дообучение.
    pub async fn list_retrain_requests(&self) -> Result<Vec<RetrainRequest>, String> {
        self.list_retrain_in_scope(None).await
    }

    pub async fn list_retrain_in_scope(
        &self,
        cameras: Option<&[String]>,
    ) -> Result<Vec<RetrainRequest>, String> {
        let pool = self.pool()?;

        let rows = query_as::<sqlx::Postgres, (i64, Vec<i64>, String, String, i64, Option<i64>)>(
            "SELECT id, event_ids, requested_by, comment,
                    (EXTRACT(EPOCH FROM created_at) * 1000)::bigint AS created_at,
                    (EXTRACT(EPOCH FROM fulfilled_at) * 1000)::bigint AS fulfilled_at
             FROM retrain_requests r
             WHERE $1::text[] IS NULL OR NOT EXISTS (
                 SELECT 1 FROM unnest(r.event_ids) AS selected(id)
                 LEFT JOIN scan_events e ON e.id=selected.id
                 LEFT JOIN cameras c ON c.id=e.camera_id
                 WHERE c.external_id IS NULL OR NOT (c.external_id=ANY($1))
             )
             ORDER BY created_at DESC",
        )
        .bind(cameras)
        .fetch_all(pool)
        .await
        .map_err(|e| format!("retrain_requests list: {e}"))?;

        Ok(rows
            .into_iter()
            .map(
                |(id, evts, by, comment, created, fulfilled)| RetrainRequest {
                    id,
                    event_ids: evts,
                    requested_by: by,
                    comment,
                    created_at: created,
                    fulfilled_at: fulfilled,
                },
            )
            .collect())
    }
}
