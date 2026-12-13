use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

use crate::repository::{Repository, TrainingJobRow};

pub fn spawn(repo: Arc<Repository>, data_dir: PathBuf) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let _ = repo.interrupt_running_training().await;
        loop {
            match repo.claim_training_job().await {
                Ok(Some(job)) => run_job(repo.clone(), &data_dir, job).await,
                Ok(None) => tokio::time::sleep(Duration::from_millis(400)).await,
                Err(error) => {
                    tracing::warn!(error, "training queue unavailable");
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
            }
        }
    })
}

async fn run_job(repo: Arc<Repository>, data_dir: &Path, job: TrainingJobRow) {
    let root = data_dir.join("training");
    let dataset = match repo.dataset_root(&job.dataset_id).await {
        Ok(Some((_, rel, _))) => root.join("datasets").join(rel),
        _ => {
            let _ = repo
                .finish_training(
                    job.id,
                    "failed",
                    Some("набор не найден"),
                    None,
                    None,
                    &json!({}),
                )
                .await;
            return;
        }
    };
    let job_dir = root.join("jobs").join(job.id.to_string());
    if std::fs::create_dir_all(&job_dir).is_err()
        || std::fs::write(
            job_dir.join("job.json"),
            json!({
                "id": job.id,
                "target": job.target,
                "mode": job.mode,
                "dataset": dataset,
                "epochs": job.epochs,
                "params": job.params,
                "out": job_dir,
            })
            .to_string(),
        )
        .is_err()
    {
        let _ = repo
            .finish_training(
                job.id,
                "failed",
                Some("не удалось подготовить задание"),
                None,
                None,
                &json!({}),
            )
            .await;
        return;
    }
    let mut command = Command::new(training_python());
    command
        .arg(script_path())
        .arg("--root")
        .arg(&root)
        .arg("--job")
        .arg(job_dir.join("job.json"))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    command.as_std_mut().process_group(0);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            let _ = repo
                .finish_training(
                    job.id,
                    "failed",
                    Some(&format!("процесс обучения не запущен: {error}")),
                    None,
                    None,
                    &json!({}),
                )
                .await;
            return;
        }
    };
    let pid = child.id();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let log_repo = repo.clone();
    let job_id = job.id;
    let logged = tokio::spawn(async move {
        if let Some(pipe) = stdout {
            let mut lines = BufReader::new(pipe).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                apply_line(&log_repo, job_id, &line).await;
            }
        }
    });
    let err_repo = repo.clone();
    let errors = tokio::spawn(async move {
        if let Some(pipe) = stderr {
            let mut lines = BufReader::new(pipe).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let _ = err_repo
                    .training_progress(job_id, "training", None, &json!({}), &format!("{line}\n"))
                    .await;
            }
        }
    });
    let status = loop {
        tokio::select! {
            status = child.wait() => break status,
            _ = tokio::time::sleep(Duration::from_millis(400)) => {
                if repo.training_job(job.id).await.ok().flatten().is_some_and(|row| row.cancel_requested) {
                    signal_group(pid);
                }
            }
        }
    };
    let _ = logged.await;
    let _ = errors.await;
    let cancelled = repo
        .training_job(job.id)
        .await
        .ok()
        .flatten()
        .is_some_and(|row| row.cancel_requested);
    if cancelled {
        let _ = repo
            .finish_training(
                job.id,
                "cancelled",
                Some("остановлено"),
                None,
                None,
                &json!({}),
            )
            .await;
        return;
    }
    let onnx = job_dir.join("model.onnx");
    if status.ok().is_some_and(|code| code.success()) && onnx.is_file() {
        let bytes = std::fs::read(&onnx).unwrap_or_default();
        let digest = hex(Sha256::digest(&bytes));
        let _ = repo
            .finish_training(
                job.id,
                "ready",
                None,
                Some(&format!("jobs/{}/model.onnx", job.id)),
                Some(&digest),
                &json!({"onnx_bytes": bytes.len()}),
            )
            .await;
    } else {
        let reason = repo
            .training_job(job.id)
            .await
            .ok()
            .flatten()
            .and_then(|row| {
                row.metrics
                    .get("error")
                    .and_then(|value| value.as_str())
                    .map(str::to_string)
            })
            .unwrap_or_else(|| "ONNX не получен".to_string());
        let _ = repo
            .finish_training(job.id, "failed", Some(&reason), None, None, &json!({}))
            .await;
    }
}

async fn apply_line(repo: &Repository, id: i64, line: &str) {
    let Some(payload) = line.strip_prefix("IREC_PROGRESS ") else {
        let _ = repo
            .training_progress(id, "training", None, &json!({}), &format!("{line}\n"))
            .await;
        return;
    };
    let Ok(value) = serde_json::from_str::<Value>(payload) else {
        return;
    };
    let stage = value
        .get("stage")
        .and_then(|item| item.as_str())
        .unwrap_or("training");
    let stage = match stage {
        "validating" | "exporting" | "inference" => stage,
        _ => "training",
    };
    let epoch = value
        .get("epoch")
        .and_then(|item| item.as_i64())
        .map(|epoch| epoch as i32);
    let _ = repo.training_progress(id, stage, epoch, &value, "").await;
}

fn training_python() -> PathBuf {
    if let Some(path) = std::env::var_os("IREC_TRAIN_PYTHON") {
        return PathBuf::from(path);
    }
    let local = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(".venv-train/bin/python");
    if local.is_file() {
        return local;
    }
    PathBuf::from("python3")
}

fn script_path() -> PathBuf {
    std::env::var_os("IREC_TRAIN_SCRIPT")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("train/controlled_job.py")
        })
}

fn signal_group(pid: Option<u32>) {
    let Some(pid) = pid else { return };
    let _ = std::process::Command::new("kill")
        .args(["-TERM", &format!("-{pid}")])
        .status();
}

fn hex(bytes: impl AsRef<[u8]>) -> String {
    bytes
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
