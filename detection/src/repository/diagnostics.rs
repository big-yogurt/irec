use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::Mutex;

use image::ImageEncoder;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::config::DiagnosticConfig;
use crate::data::Frame;
use crate::preprocess::Prepare;

use super::Repository;

pub struct DiagnosticStore {
    root: PathBuf,
    policy: DiagnosticConfig,
    writes: Mutex<()>,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct DiagnosticRecord {
    pub path: String,
    pub checksum: String,
    pub retention_days: u32,
}

impl DiagnosticStore {
    pub(crate) fn new(data: &std::path::Path, policy: DiagnosticConfig) -> Self {
        Self {
            root: data.join("diagnostics"),
            policy,
            writes: Mutex::new(()),
        }
    }

    pub fn save_successful(&self) -> bool {
        self.policy.save_successful
    }

    pub fn write(&self, event_id: i64, image: &Frame) -> io::Result<Option<DiagnosticRecord>> {
        if self.policy.max_bytes == 0 || image.data.len() != image.expected_len() {
            return Ok(None);
        }
        let gray = Prepare::grayscale(image);
        let mut bytes = Vec::new();
        image::codecs::png::PngEncoder::new(&mut bytes)
            .write_image(
                &gray.data,
                gray.width,
                gray.height,
                image::ExtendedColorType::L8,
            )
            .map_err(io::Error::other)?;

        let _guard = self.writes.lock().unwrap();
        std::fs::create_dir_all(&self.root)?;
        let occupied = std::fs::read_dir(&self.root)?.try_fold(0u64, |total, entry| {
            let metadata = entry?.metadata()?;
            Ok::<_, io::Error>(total.saturating_add(metadata.len()))
        })?;
        if occupied.saturating_add(bytes.len() as u64) > self.policy.max_bytes {
            return Ok(None);
        }
        let filename = format!("{event_id}.png");
        let temporary = self.root.join(format!("{event_id}.png.tmp"));
        let target = self.root.join(&filename);
        let mut file = std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&temporary)?;
        let result = file
            .write_all(&bytes)
            .and_then(|()| file.sync_all())
            .and_then(|()| std::fs::rename(&temporary, target));
        if let Err(error) = result {
            let _ = std::fs::remove_file(temporary);
            return Err(error);
        }
        let checksum = Sha256::digest(&bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        Ok(Some(DiagnosticRecord {
            path: format!("diagnostics/{filename}"),
            checksum,
            retention_days: self.policy.retention_days,
        }))
    }

    fn remove(&self, id: i64) -> io::Result<()> {
        let _guard = self.writes.lock().unwrap();
        match std::fs::remove_file(self.root.join(format!("{id}.png"))) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            result => result,
        }
    }

    pub fn read(&self, id: i64) -> io::Result<Vec<u8>> {
        let path = self.root.join(format!("{id}.png"));
        if std::fs::symlink_metadata(&path)?.file_type().is_symlink() {
            return Err(io::Error::other("invalid diagnostic file"));
        }
        std::fs::read(path)
    }
}

impl Repository {
    pub async fn prune_diagnostics(&self) -> Result<(), String> {
        let pool = self.pool()?;
        let ids = sqlx::query_scalar(
            "SELECT event_id FROM diagnostic_files d WHERE event_id IS NOT NULL
             AND created_at + make_interval(days => retention_days) < now()
             AND NOT EXISTS (SELECT 1 FROM retrain_requests r WHERE d.event_id = ANY(r.event_ids))
             LIMIT 100",
        )
        .fetch_all(pool)
        .await
        .map_err(|error| error.to_string())?;
        for id in ids {
            let mut transaction = pool.begin().await.map_err(|error| error.to_string())?;
            sqlx::query("SELECT id FROM scan_events WHERE id=$1 FOR UPDATE")
                .bind(id)
                .execute(&mut *transaction)
                .await
                .map_err(|error| error.to_string())?;
            let protected: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM retrain_requests WHERE $1 = ANY(event_ids))",
            )
            .bind(id)
            .fetch_one(&mut *transaction)
            .await
            .map_err(|error| error.to_string())?;
            if !protected {
                self.diagnostics()
                    .remove(id)
                    .map_err(|error| error.to_string())?;
                sqlx::query("UPDATE scan_events SET image_path=NULL WHERE id=$1")
                    .bind(id)
                    .execute(&mut *transaction)
                    .await
                    .map_err(|error| error.to_string())?;
                sqlx::query("DELETE FROM diagnostic_files WHERE event_id=$1")
                    .bind(id)
                    .execute(&mut *transaction)
                    .await
                    .map_err(|error| error.to_string())?;
                transaction
                    .commit()
                    .await
                    .map_err(|error| error.to_string())?;
            }
        }
        Ok(())
    }

    pub async fn diagnostic_camera(&self, id: i64) -> Result<Option<String>, String> {
        sqlx::query_scalar(
            "SELECT c.external_id FROM scan_events e JOIN cameras c ON c.id=e.camera_id
                            JOIN diagnostic_files d ON d.event_id=e.id WHERE e.id=$1",
        )
        .bind(id)
        .fetch_optional(self.pool()?)
        .await
        .map_err(|error| error.to_string())
    }
}

impl Repository {
    /// Call before starting any writer. A failed DB or journal read must preserve files.
    pub async fn reconcile_diagnostics_on_startup(&self) -> Result<(), String> {
        let storage = self.diagnostics();
        if storage.root.is_symlink() {
            return Err("diagnostic directory must not be a symlink".into());
        }
        let directory = match std::fs::read_dir(&storage.root) {
            Ok(directory) => directory,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error.to_string()),
        };
        let pending: std::collections::HashSet<_> = self
            .journal
            .lock()
            .map_err(|e| e.to_string())?
            .read_all()
            .map_err(|e| e.to_string())?
            .into_iter()
            .filter_map(|entry| entry.event.id)
            .collect();
        let mut candidates = Vec::new();
        for entry in directory {
            let entry = entry.map_err(|e| e.to_string())?;
            if !entry.file_type().map_err(|e| e.to_string())?.is_file() {
                continue;
            }
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            let Some(number) = name
                .strip_suffix(".png.tmp")
                .or_else(|| name.strip_suffix(".png"))
            else {
                continue;
            };
            let Ok(id) = number.parse::<i64>() else {
                continue;
            };
            if number == id.to_string() && !pending.contains(&id) {
                candidates.push((id, entry.path()));
            }
        }
        for chunk in candidates.chunks(512) {
            let ids: Vec<_> = chunk.iter().map(|item| item.0).collect();
            let kept: Vec<i64> = sqlx::query_scalar(
                "SELECT id FROM scan_events WHERE id=ANY($1) AND image_path IS NOT NULL
                 UNION SELECT event_id FROM diagnostic_files WHERE event_id=ANY($1)",
            )
            .bind(&ids)
            .fetch_all(self.pool()?)
            .await
            .map_err(|e| e.to_string())?;
            for (id, path) in chunk {
                if !kept.contains(id) {
                    // Preserve unmatched files across restores to another database.
                    let quarantine = storage.root.with_file_name("diagnostics-unlinked");
                    if quarantine.is_symlink() {
                        return Err("invalid diagnostic quarantine".into());
                    }
                    std::fs::create_dir_all(&quarantine).map_err(|e| e.to_string())?;
                    let target = quarantine.join(format!("{id}-{}", uuid::Uuid::new_v4()));
                    std::fs::rename(path, target).map_err(|e| e.to_string())?;
                }
            }
        }
        Ok(())
    }
}
