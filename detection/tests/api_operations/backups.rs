use std::time::Duration;

use axum::http::StatusCode;
use rdm_vision::auth::ApiKeyService;
use rdm_vision::backup::BackupService;
use serde_json::Value;
use uuid::Uuid;

use super::fixture::Fixture;

#[tokio::test]
#[ignore = "requires PostgreSQL backup CLI"]
async fn recover_archives_across_restart() {
    let f = Fixture::new(None).await;
    let job = f
        .post("/api/backups", &f.admin, Value::Null, StatusCode::ACCEPTED)
        .await;
    let job_id = Uuid::parse_str(job["id"].as_str().unwrap()).unwrap();
    let job_path = format!("/api/backups/{job_id}");
    let owner: i64 = sqlx::query_scalar("SELECT owner_key_id FROM backup_jobs WHERE id=$1")
        .bind(job_id)
        .fetch_one(f.repo.pool_ref().unwrap())
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            let job = f.get(&job_path, &f.admin).await;
            if job["state"] != "running" {
                assert_eq!(job["state"], "succeeded");
                assert!(
                    f.data
                        .join("backups")
                        .join(job["artifact"].as_str().unwrap())
                        .is_file()
                );
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap();

    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO backup_jobs (id,owner_key_id,state) VALUES ($1,$2,'running')")
        .bind(id)
        .bind(owner)
        .execute(f.repo.pool_ref().unwrap())
        .await
        .unwrap();
    let command = tokio::process::Command::new("scripts/backup-db.sh")
        .env("VISION_BACKUP_JOB_ID", id.to_string())
        .arg(&f.url)
        .arg(f.data.join("backups"))
        .arg(f.data.join("config.json"))
        .arg(&f.data)
        .output()
        .await
        .unwrap();
    assert!(
        command.status.success(),
        "{}",
        String::from_utf8_lossy(&command.stderr)
    );
    // The archive was published, but there was no write of the terminal state.
    let before: String = sqlx::query_scalar("SELECT state FROM backup_jobs WHERE id=$1")
        .bind(id)
        .fetch_one(f.repo.pool_ref().unwrap())
        .await
        .unwrap();
    assert_eq!(before, "running");
    let unfinished = Uuid::new_v4();
    sqlx::query("INSERT INTO backup_jobs (id,owner_key_id,state) VALUES ($1,$2,'running')")
        .bind(unfinished)
        .bind(owner)
        .execute(f.repo.pool_ref().unwrap())
        .await
        .unwrap();
    let restarted = BackupService::new(
        f.repo.pool_ref().unwrap().clone(),
        f.url.clone(),
        f.data.join("config.json"),
        f.data.clone(),
    );
    restarted.interrupt_existing().await.unwrap();
    restarted.interrupt_existing().await.unwrap();

    let persisted: (String, Option<String>) =
        sqlx::query_as("SELECT state, artifact FROM backup_jobs WHERE id=$1")
            .bind(id)
            .fetch_one(f.repo.pool_ref().unwrap())
            .await
            .unwrap();
    assert_eq!(
        persisted,
        ("succeeded".into(), Some(format!("vision_{id}.tar.gz")))
    );

    let recovered = f.get(&format!("/api/backups/{id}"), &f.admin).await;
    assert_eq!(recovered["state"], "succeeded");
    assert_eq!(recovered["artifact"], format!("vision_{id}.tar.gz"));
    let archive_path = f
        .data
        .join("backups")
        .join(recovered["artifact"].as_str().unwrap());
    let contents = tokio::process::Command::new("tar")
        .arg("-tzf")
        .arg(archive_path)
        .output()
        .await
        .unwrap();
    assert!(contents.status.success());
    assert!(String::from_utf8_lossy(&contents.stdout).contains("./vision.dump"));
    let interrupted = f.get(&format!("/api/backups/{unfinished}"), &f.admin).await;
    assert_eq!(interrupted["state"], "interrupted");
    assert!(interrupted["artifact"].is_null());
    let other = ApiKeyService::new(f.repo.pool_ref().cloned())
        .create("admin", "another backup owner", None)
        .await
        .unwrap();
    f.call(
        "GET",
        &format!("/api/backups/{id}"),
        &other.value,
        Value::Null,
        StatusCode::NOT_FOUND,
    )
    .await;
}
