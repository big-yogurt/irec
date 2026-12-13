//! API-ключи и роли.
//!
//! Доступ к сервису — только по API-ключам. Хранится SHA-256 хеш
//! и префикс ключа (первые 8 символов) для поиска.
//! Роль определяет право на операцию.

use sqlx::{PgPool, query, query_as};

use super::{Access, Operation, Role};

/// Сгенерированный ключ: открытое значение и префикс для БД.
pub struct GeneratedKey {
    /// Полное значение ключа (показывается оператору один раз).
    pub value: String,
    /// Префикс (первые 8 символов) — хранится в БД для поиска.
    pub prefix: String,
}

/// Сервис выпуска, проверки и отзыва ключей.
pub struct ApiKeyService {
    pool: Option<PgPool>,
}

impl ApiKeyService {
    pub fn new(pool: Option<PgPool>) -> Self {
        Self { pool }
    }

    /// Выпустить новый ключ. Возвращает открытое значение и префикс.
    pub async fn create(
        &self,
        role: &str,
        owner_label: &str,
        expires_at: Option<i64>,
    ) -> Result<GeneratedKey, String> {
        self.create_scoped(role, owner_label, expires_at, None)
            .await
    }

    pub async fn create_scoped(
        &self,
        role: &str,
        owner_label: &str,
        expires_at: Option<i64>,
        cameras: Option<&[String]>,
    ) -> Result<GeneratedKey, String> {
        let Some(pool) = &self.pool else {
            return Err("database not connected".to_string());
        };

        // Генерация: 64 случайных hex-символа (32 байта энтропии).
        // ThreadRng не Send, поэтому используем StdRng через make_rng.
        use rand::distr::Alphanumeric;
        use rand::distr::Distribution;
        use rand::rngs::StdRng;
        let mut rng: StdRng = rand::make_rng();
        let raw: String = (0..64)
            .map(|_| Alphanumeric.sample(&mut rng) as char)
            .collect();

        let prefix: String = raw.chars().take(8).collect();
        let hash = sha256_hex(&raw);

        let mut transaction = pool.begin().await.map_err(|error| error.to_string())?;
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO api_keys (key_prefix, key_hash, role, owner_label, expires_at, all_cameras)
             VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
        )
        .bind(&prefix)
        .bind(&hash)
        .bind(role)
        .bind(owner_label)
        .bind(expiration(expires_at)?)
        .bind(cameras.is_none())
        .fetch_one(&mut *transaction)
        .await
        .map_err(|error| error.to_string())?;

        if let Some(cameras) = cameras {
            let inserted = query(
                "INSERT INTO camera_keys (key_id, camera_id)
                 SELECT $1, id FROM cameras WHERE external_id = ANY($2)",
            )
            .bind(id)
            .bind(cameras)
            .execute(&mut *transaction)
            .await
            .map_err(|error| error.to_string())?;
            if inserted.rows_affected() != cameras.len() as u64 {
                return Err("unknown or duplicate camera".into());
            }
        }
        transaction
            .commit()
            .await
            .map_err(|error| error.to_string())?;
        Ok(GeneratedKey { value: raw, prefix })
    }

    /// Resolve credentials, preserving datastore failures separately from invalid keys.
    pub async fn lookup_access(&self, key: &str) -> Result<Option<Access>, sqlx::Error> {
        let pool = self.pool.as_ref().ok_or(sqlx::Error::PoolClosed)?;
        let prefix: String = key.chars().take(8).collect();
        let hash = sha256_hex(key);
        let row = query_as::<_, (i64, String, bool, Vec<String>)>(
            "SELECT k.id, k.role, k.all_cameras, ARRAY(
                SELECT c.external_id FROM camera_keys ck JOIN cameras c ON c.id = ck.camera_id
                WHERE ck.key_id = k.id ORDER BY c.external_id
             )
             FROM api_keys k
             WHERE k.key_prefix = $1 AND k.key_hash = $2 AND k.revoked_at IS NULL
               AND (k.expires_at IS NULL OR k.expires_at > now())",
        )
        .bind(&prefix)
        .bind(&hash)
        .fetch_optional(pool)
        .await?;
        let Some((key_id, role, all_cameras, cameras)) = row else {
            return Ok(None);
        };
        let role = Role::parse(&role)
            .ok_or_else(|| sqlx::Error::Protocol("invalid stored API role".into()))?;
        Ok(Some(Access {
            key_id,
            role,
            prefix,
            cameras: (!all_cameras).then_some(cameras),
        }))
    }

    pub async fn access(&self, key: &str) -> Option<Access> {
        self.lookup_access(key).await.ok().flatten()
    }

    pub async fn validate_basic(&self, key: &str) -> Option<Role> {
        self.access(key).await.map(|access| access.role)
    }

    /// Проверить ключ и право на операцию. Возвращает роль,
    /// если ключ валиден и право есть.
    pub async fn validate(&self, key: &str, op: Operation) -> Option<Role> {
        let role = self.validate_basic(key).await?;
        if role.allows(op) {
            return Some(role);
        }
        None
    }

    /// Список ключей (без хешей и открытых значений).
    pub async fn list(&self) -> Result<Vec<serde_json::Value>, String> {
        let Some(pool) = &self.pool else {
            return Err("database not connected".to_string());
        };

        let rows = query_as::<sqlx::Postgres, (i64, String, String, String, Option<i64>, bool)>(
            "SELECT id, key_prefix, role, owner_label,
                    (EXTRACT(EPOCH FROM expires_at) * 1000)::bigint, revoked_at IS NOT NULL
             FROM api_keys
             ORDER BY id",
        )
        .fetch_all(pool)
        .await
        .map_err(|e| format!("api_keys list: {e}"))?;

        let result: Vec<serde_json::Value> = rows
            .into_iter()
            .map(|(id, prefix, role, label, expires, revoked)| {
                serde_json::json!({
                    "id": id,
                    "prefix": prefix,
                    "role": role,
                    "owner_label": label,
                    "expires_at": expires,
                    "revoked": revoked,
                })
            })
            .collect();

        Ok(result)
    }

    /// Отозвать ключ.
    pub async fn revoke(&self, id: i64) -> Result<(), String> {
        let Some(pool) = &self.pool else {
            return Err("database not connected".to_string());
        };

        query("UPDATE api_keys SET revoked_at = COALESCE(revoked_at, now()) WHERE id = $1")
            .bind(id)
            .execute(pool)
            .await
            .map_err(|e| format!("api_keys revoke: {e}"))?;

        Ok(())
    }

    pub async fn renew(&self, id: i64, expires_at: i64) -> Result<bool, String> {
        let pool = self.pool.as_ref().ok_or("database not connected")?;
        let result =
            query("UPDATE api_keys SET expires_at = $2 WHERE id = $1 AND revoked_at IS NULL")
                .bind(id)
                .bind(expiration(Some(expires_at))?)
                .execute(pool)
                .await
                .map_err(|error| error.to_string())?;
        Ok(result.rows_affected() == 1)
    }

    /// Префикс ключа по открытому значению (для аудита).
    pub async fn prefix_for(&self, key: &str) -> Option<String> {
        Some(key.chars().take(8).collect())
    }
}

fn expiration(millis: Option<i64>) -> Result<Option<time::OffsetDateTime>, String> {
    millis
        .map(|value| time::OffsetDateTime::from_unix_timestamp_nanos(i128::from(value) * 1_000_000))
        .transpose()
        .map_err(|error| error.to_string())
}

/// SHA-256 хеш в hex (lowercase).
fn sha256_hex(s: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(s.as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{:02x}", b))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_deterministic() {
        let h1 = sha256_hex("test-key");
        let h2 = sha256_hex("test-key");
        assert_eq!(h1, h2);
        assert_eq!(h1.len(), 64);
    }
}
