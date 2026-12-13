use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use sha2::{Digest, Sha256};

use crate::config::DetectConfig;
use crate::data::{Frame, PixelFormat, Region};
use crate::error::{AppError, Result};
use crate::geometry::{ContourCheck, check_contour};
use crate::repository::{ModelVersion, Repository};

use super::Detector;

const MAX_MODEL_BYTES: u64 = 128 * 1024 * 1024;

pub struct ModelRuntime {
    configured: DetectConfig,
    directory: PathBuf,
    active: Mutex<Option<(Detector, i32)>>,
    publication: tokio::sync::Mutex<()>,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum PublishError {
    #[error("model not found")]
    Missing,
    #[error("model already published")]
    AlreadyPublished,
    #[error("model validation failed: {0}")]
    Invalid(AppError),
    #[error("model publication datastore failed: {0}")]
    Storage(String),
    #[error("model publication task failed: {0}")]
    Task(#[from] tokio::task::JoinError),
}

impl ModelRuntime {
    pub fn new(configured: DetectConfig) -> Result<Self> {
        let runtime = Self::inactive(configured)?;
        runtime.bootstrap()?;
        Ok(runtime)
    }

    pub async fn start(configured: DetectConfig, repo: &Repository) -> Result<Arc<Self>> {
        let runtime = Arc::new(Self::inactive(configured)?);
        if let Err(error) = runtime.restore_published(repo).await {
            tracing::warn!(%error, "published model unavailable at startup");
        }
        if runtime.version().is_none() {
            let loader = runtime.clone();
            tokio::task::spawn_blocking(move || loader.bootstrap())
                .await
                .map_err(|error| AppError::Detect(error.to_string()))??;
        }
        Ok(runtime)
    }

    fn inactive(configured: DetectConfig) -> Result<Self> {
        let model = Path::new(&configured.model_path);
        let parent = model
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let directory = parent.canonicalize()?;
        Ok(Self {
            configured,
            directory,
            active: Mutex::new(None),
            publication: tokio::sync::Mutex::new(()),
        })
    }

    fn bootstrap(&self) -> Result<()> {
        if let Some(expected) = &self.configured.bootstrap_sha256 {
            let path = Path::new(&self.configured.model_path).canonicalize()?;
            let bytes = self.verified_bytes(&path, expected)?;
            let detector = Detector::from_bytes(self.configured.clone(), &bytes)?;
            let control = self
                .configured
                .control_image
                .as_deref()
                .unwrap_or("control.png");
            let checked =
                self.verify_control(detector, control, self.configured.confidence_threshold)?;
            // DB publications start at 1. Version 0 identifies a pinned local bootstrap.
            self.activate(checked, 0);
        }
        Ok(())
    }

    pub fn version(&self) -> Option<i32> {
        self.active
            .lock()
            .unwrap()
            .as_ref()
            .map(|(_, version)| *version)
    }

    pub fn find(&self, frame: &Frame, confidence: f32) -> (Result<Vec<Region>>, Option<i32>) {
        match self.active.lock().unwrap().as_mut() {
            Some((detector, version)) => (detector.find(frame, confidence), Some(*version)),
            None => (Err(AppError::Detect("no validated model".into())), None),
        }
    }

    /// Validate, persist and activate a model as one application operation.
    /// Once the task starts, disconnecting the HTTP client cannot interrupt the
    /// update between PostgreSQL and the in-memory detector.
    pub(crate) async fn publish(
        self: &Arc<Self>,
        repo: Arc<Repository>,
        id: i64,
        key_prefix: String,
        control_image: String,
        confidence: f32,
    ) -> std::result::Result<(), PublishError> {
        let runtime = self.clone();
        tokio::spawn(async move {
            let _guard = runtime.publication.lock().await;
            let model = repo
                .list_model_versions()
                .await
                .map_err(PublishError::Storage)?
                .into_iter()
                .find(|model| model.id == id)
                .ok_or(PublishError::Missing)?;
            if model.published_at.is_some() {
                return Err(PublishError::AlreadyPublished);
            }
            let version = model.version;
            let validator = runtime.clone();
            let detector = tokio::task::spawn_blocking(move || {
                let candidate = validator.load(&model)?;
                validator.verify_control(candidate, &control_image, confidence)
            })
            .await?
            .map_err(PublishError::Invalid)?;
            if !repo
                .try_publish_model(id, &key_prefix)
                .await
                .map_err(PublishError::Storage)?
            {
                return Err(PublishError::AlreadyPublished);
            }
            runtime.activate(detector, version);
            Ok(())
        })
        .await?
    }

    fn activate(&self, detector: Detector, version: i32) {
        *self.active.lock().unwrap() = Some((detector, version));
    }

    fn verified_bytes(&self, path: &Path, expected: &str) -> Result<Vec<u8>> {
        if !path.starts_with(&self.directory) {
            return Err(AppError::Detect(
                "model outside configured directory".into(),
            ));
        }
        let file = std::fs::File::open(path)?;
        if !file.metadata()?.is_file() {
            return Err(AppError::Detect("expected an ONNX file".into()));
        }
        let mut bytes = Vec::new();
        file.take(MAX_MODEL_BYTES + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_MODEL_BYTES {
            return Err(AppError::Detect("model file too large".into()));
        }
        let checksum: String = Sha256::digest(&bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        if !checksum.eq_ignore_ascii_case(expected) {
            return Err(AppError::Detect("model checksum mismatch".into()));
        }
        Ok(bytes)
    }

    fn load(&self, model: &ModelVersion) -> Result<Detector> {
        let path = self.resolve(&model.file_path)?;
        let bytes = self.verified_bytes(&path, &model.checksum)?;
        let size = self.configured.input_size;
        if model.input_shape != format!("1x3x{size}x{size}") {
            return Err(AppError::Detect(
                "model input shape does not match the deployed profile".into(),
            ));
        }
        let detector = Detector::from_bytes(self.configured.clone(), &bytes)?;
        if model.output_shape != detector.output_shape() {
            return Err(AppError::Detect(
                "model output shape does not match its registration".into(),
            ));
        }
        Ok(detector)
    }

    fn verify_control(
        &self,
        mut detector: Detector,
        control_image: &str,
        confidence: f32,
    ) -> Result<Detector> {
        let path = self.resolve(control_image)?;
        let mut reader = image::ImageReader::open(path)?.with_guessed_format()?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(4096);
        limits.max_image_height = Some(4096);
        limits.max_alloc = Some(64 * 1024 * 1024);
        reader.limits(limits);
        let image = reader
            .decode()
            .map_err(|error| AppError::Detect(error.to_string()))?
            .into_luma8();
        let (width, height) = image.dimensions();
        let frame = Frame {
            width,
            height,
            data: image.into_raw(),
            format: PixelFormat::Gray8,
            camera_id: String::new(),
            captured_at: std::time::SystemTime::now(),
        };
        let regions = detector.find(&frame, confidence)?;
        if !regions.iter().any(|region| {
            check_contour(&region.corners, width as f32, height as f32) == ContourCheck::Valid
        }) {
            return Err(AppError::Detect(
                "no valid candidate on the control image".into(),
            ));
        }
        Ok(detector)
    }

    /// Recheck the registry after an offline start, including local version zero.
    pub async fn retry_publication(self: &Arc<Self>, repo: &Repository) -> anyhow::Result<()> {
        if matches!(self.version(), None | Some(0)) {
            self.restore_published(repo).await?;
        }
        Ok(())
    }

    pub async fn restore_published(self: &Arc<Self>, repo: &Repository) -> anyhow::Result<()> {
        let _guard = self.publication.lock().await;
        let model = repo
            .latest_publication()
            .await
            .map_err(anyhow::Error::msg)?;
        if let Some(model) = model
            && self.version() != Some(model.version)
        {
            let loader = self.clone();
            let version = model.version;
            let detector = tokio::task::spawn_blocking(move || loader.load(&model)).await??;
            self.activate(detector, version);
        }
        Ok(())
    }

    fn resolve(&self, path: &str) -> Result<PathBuf> {
        let path = self.directory.join(path).canonicalize()?;
        if !path.starts_with(&self.directory) {
            return Err(AppError::Detect(
                "path outside the configured model directory".into(),
            ));
        }
        Ok(path)
    }
}
