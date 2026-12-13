use sqlx::query_as;

use super::Repository;
use super::model::{CodeEncoding, Corners, ScanEvent, ScanEventState, ScanFilter, StatsRow};

impl Repository {
    /// Журнал за период с фильтром.
    /// Все условия параметризованы; отсутствие фильтра — NULL-привязка.
    pub async fn list_events(&self, filter: &ScanFilter) -> Result<Vec<ScanEvent>, String> {
        self.list_events_in_scope(filter, None).await
    }

    pub async fn list_events_in_scope(
        &self,
        filter: &ScanFilter,
        cameras: Option<&[String]>,
    ) -> Result<Vec<ScanEvent>, String> {
        self.event_page(filter, cameras, None)
            .await
            .map(|page| page.0)
    }

    pub async fn event_page(
        &self,
        filter: &ScanFilter,
        cameras: Option<&[String]>,
        after: Option<i64>,
    ) -> Result<(Vec<ScanEvent>, i64), String> {
        let pool = self.pool()?;
        // Read before the initial snapshot. Concurrent commits may repeat but cannot be skipped.
        let watermark = sqlx::query_scalar::<_, i64>("SELECT revision FROM vision.event_clock")
            .fetch_one(pool)
            .await
            .map_err(|error| error.to_string())?;
        // A database restored from backup may predate the client's cursor.
        if after.is_some_and(|cursor| cursor > watermark) {
            return Ok((Vec::new(), watermark));
        }

        let rows = query_as::<_, EventRow>(
            "SELECT e.id, e.camera_id, e.frame_index,
                    (EXTRACT(EPOCH FROM e.captured_at) * 1000)::float8 AS captured_at,
                    e.state, e.corners, e.code, e.code_encoding,
                    e.model_version, e.settings_version, e.recovery_request_id,
                    e.duration_ms, e.image_path, e.error_message, c.external_id, e.revision,
                    e.code_bytes
             FROM scan_events e
             JOIN cameras c ON c.id = e.camera_id
             WHERE ($1::text IS NULL OR c.external_id = $1)
               AND ($2::bigint IS NULL OR e.captured_at >= to_timestamp($2::bigint / 1000.0))
               AND ($3::bigint IS NULL OR e.captured_at <= to_timestamp($3::bigint / 1000.0))
               AND ($6::text[] IS NULL OR c.external_id = ANY($6))
               AND ($7::bigint IS NULL OR e.revision > $7)
             ORDER BY CASE WHEN $7::bigint IS NOT NULL THEN e.revision END,
                      e.created_at DESC, e.id DESC
             LIMIT $4 OFFSET $5",
        )
        .bind(filter.camera_external_id.clone())
        .bind(filter.from_unix_millis)
        .bind(filter.to_unix_millis)
        .bind(filter.limit.unwrap_or(100))
        .bind(filter.offset.unwrap_or(0))
        .bind(cameras)
        .bind(after)
        .fetch_all(pool)
        .await
        .map_err(|e| format!("list_events: {e}"))?;

        let cursor = if let Some(previous) = after {
            rows.last().map_or(previous, |row| row.revision)
        } else {
            watermark
        };
        Ok((rows.into_iter().map(row_to_event).collect(), cursor))
    }

    pub async fn events_after(
        &self,
        anchor: i64,
        filter: &ScanFilter,
        cameras: Option<&[String]>,
    ) -> Result<Option<Vec<ScanEvent>>, String> {
        let pool = self.pool()?;
        let cursor = query_as::<_, (time::OffsetDateTime, i64)>(
            "SELECT e.created_at, e.id FROM scan_events e JOIN cameras c ON c.id=e.camera_id
             WHERE e.id=$1 AND ($2::text[] IS NULL OR c.external_id=ANY($2))",
        )
        .bind(anchor)
        .bind(cameras)
        .fetch_optional(pool)
        .await
        .map_err(|error| error.to_string())?;
        let Some((created_at, id)) = cursor else {
            return Ok(None);
        };
        let rows = query_as::<_, EventRow>(
            "SELECT e.id, e.camera_id, e.frame_index,
                    (EXTRACT(EPOCH FROM e.captured_at) * 1000)::float8 AS captured_at,
                    e.state, e.corners, e.code, e.code_encoding, e.model_version,
                    e.settings_version, e.recovery_request_id, e.duration_ms, e.image_path,
                    e.error_message, c.external_id, e.revision, e.code_bytes
             FROM scan_events e JOIN cameras c ON c.id=e.camera_id
             WHERE (e.created_at, e.id) > ($1, $2)
               AND ($3::text IS NULL OR c.external_id=$3)
               AND ($4::text[] IS NULL OR c.external_id=ANY($4))
               AND ($5::bigint IS NULL OR e.captured_at >= to_timestamp($5::bigint / 1000.0))
               AND ($6::bigint IS NULL OR e.captured_at <= to_timestamp($6::bigint / 1000.0))
             ORDER BY e.created_at, e.id LIMIT $7",
        )
        .bind(created_at)
        .bind(id)
        .bind(&filter.camera_external_id)
        .bind(cameras)
        .bind(filter.from_unix_millis)
        .bind(filter.to_unix_millis)
        .bind(filter.limit.unwrap_or(100))
        .fetch_all(pool)
        .await
        .map_err(|error| error.to_string())?;
        Ok(Some(rows.into_iter().map(row_to_event).collect()))
    }

    /// Статистика за период: доли состояний, разложение по камерам.
    pub async fn stats(&self, from: i64, to: i64) -> Result<Vec<StatsRow>, String> {
        self.stats_in_scope(from, to, None).await
    }

    pub async fn stats_in_scope(
        &self,
        from: i64,
        to: i64,
        cameras: Option<&[String]>,
    ) -> Result<Vec<StatsRow>, String> {
        let pool = self.pool()?;

        let rows = query_as::<_, (String, i64, Option<String>, Option<String>, f64)>(
            "SELECT e.state, COUNT(*) AS cnt, c.external_id, NULLIF(c.part_type, ''),
                    COUNT(*)::float8 / (SUM(COUNT(*)) OVER (PARTITION BY c.external_id))::float8
             FROM scan_events e
             JOIN cameras c ON c.id = e.camera_id
             WHERE e.captured_at >= to_timestamp($1::bigint / 1000.0) AND e.captured_at <= to_timestamp($2::bigint / 1000.0)
               AND ($3::text[] IS NULL OR c.external_id = ANY($3))
             GROUP BY e.state, c.external_id, c.part_type
             ORDER BY c.external_id NULLS LAST, e.state",
        )
        .bind(from)
        .bind(to)
        .bind(cameras)
        .fetch_all(pool)
        .await
        .map_err(|e| format!("stats: {e}"))?;

        Ok(rows
            .into_iter()
            .map(|(state, count, cam, part, fraction)| StatsRow {
                state,
                count,
                fraction,
                camera_external_id: cam,
                part_type: part,
            })
            .collect())
    }

    /// Выгрузка отчёта в CSV.
    pub async fn export_csv(&self, from: i64, to: i64) -> Result<String, String> {
        self.export_csv_in_scope(from, to, None).await
    }

    pub async fn export_csv_in_scope(
        &self,
        from: i64,
        to: i64,
        cameras: Option<&[String]>,
    ) -> Result<String, String> {
        let rows = self.stats_in_scope(from, to, cameras).await?;

        let mut out = String::from("state,count,camera,part_type,fraction\r\n");
        for row in &rows {
            use std::fmt::Write as _;
            let camera = csv_cell(row.camera_external_id.as_deref().unwrap_or(""));
            let part = csv_cell(row.part_type.as_deref().unwrap_or(""));
            let _ = write!(
                out,
                "{},{},{},{},{:.6}\r\n",
                row.state, row.count, camera, part, row.fraction
            );
        }

        Ok(out)
    }

    pub async fn export_event_csv_in_scope(
        &self,
        from: i64,
        to: i64,
        cameras: Option<&[String]>,
    ) -> Result<String, String> {
        let filter = ScanFilter {
            camera_external_id: None,
            from_unix_millis: Some(from),
            to_unix_millis: Some(to),
            limit: Some(500),
            offset: Some(0),
        };
        let events = self.list_events_in_scope(&filter, cameras).await?;
        let mut out = String::from("id,camera,state,code,code_hex,code_length,captured_at\r\n");
        for event in events {
            use std::fmt::Write as _;
            let _ = write!(
                out,
                "{},{},{},{},{},{},{}\r\n",
                event.id.unwrap_or(0),
                csv_cell(event.camera_external_id.as_deref().unwrap_or("")),
                event.state.as_str(),
                csv_cell(event.code.as_deref().unwrap_or("")),
                csv_cell(event.code_hex.as_deref().unwrap_or("")),
                event.code_length.unwrap_or(0),
                event.captured_at
            );
        }
        Ok(out)
    }
}

#[derive(sqlx::FromRow)]
struct EventRow {
    id: i64,
    camera_id: i64,
    frame_index: i64,
    captured_at: f64,
    state: String,
    corners: Option<serde_json::Value>,
    code: Option<String>,
    code_encoding: Option<String>,
    model_version: Option<i32>,
    settings_version: Option<i32>,
    recovery_request_id: Option<String>,
    duration_ms: Option<i32>,
    image_path: Option<String>,
    error_message: Option<String>,
    external_id: String,
    revision: i64,
    code_bytes: Option<Vec<u8>>,
}

pub(crate) fn csv_cell(value: &str) -> String {
    let guarded = if value.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{value}")
    } else {
        value.to_owned()
    };
    if guarded.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", guarded.replace('"', "\"\""))
    } else {
        guarded
    }
}

fn row_to_event(row: EventRow) -> ScanEvent {
    let mut event = ScanEvent {
        id: Some(row.id),
        camera_id: row.camera_id,
        camera_external_id: Some(row.external_id),
        frame_index: row.frame_index,
        captured_at: row.captured_at as i64,
        state: ScanEventState::parse(&row.state).unwrap_or(ScanEventState::Error),
        corners: row
            .corners
            .and_then(|v| serde_json::from_value::<Corners>(v).ok()),
        code: row.code,
        code_encoding: row.code_encoding.as_deref().and_then(|s| match s {
            "utf8" => Some(CodeEncoding::Utf8),
            "hex" => Some(CodeEncoding::Hex),
            "base64" => Some(CodeEncoding::Base64),
            _ => None,
        }),
        code_bytes: row.code_bytes,
        code_hex: None,
        code_length: None,
        model_version: row.model_version,
        settings_version: row.settings_version,
        recovery_request_id: row.recovery_request_id,
        duration_ms: row.duration_ms,
        image_path: row.image_path,
        error_message: row.error_message,
    };
    event.fill_payload_view();
    event
}

impl Repository {
    pub(crate) async fn page_attempts(
        &self,
        ids: &[i64],
    ) -> Result<std::collections::HashMap<i64, serde_json::Value>, String> {
        if ids.is_empty() {
            return Ok(Default::default());
        }
        let rows = query_as::<_, (i64, serde_json::Value)>(
            "SELECT event_id, jsonb_agg(jsonb_build_object(
               'attempt_number', attempt_number, 'transform', transform,
               'success', success, 'duration_ms', duration_ms) ORDER BY attempt_number)
             FROM decode_attempts WHERE event_id=ANY($1) GROUP BY event_id",
        )
        .bind(ids)
        .fetch_all(self.pool()?)
        .await
        .map_err(|error| error.to_string())?;
        Ok(rows.into_iter().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::csv_cell;

    #[test]
    fn csv_guards_formulas_and_keeps_binary_hex() {
        assert_eq!(csv_cell("=cmd"), "'=cmd");
        assert_eq!(csv_cell("+1"), "'+1");
        assert_eq!(csv_cell("00ff1d20"), "00ff1d20");
        assert_eq!(csv_cell("a,b"), "\"a,b\"");
        assert_eq!(csv_cell("ok"), "ok");
    }
}
