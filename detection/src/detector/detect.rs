use ort::ep::ExecutionProviderDispatch;
use ort::session::Session;
use ort::session::builder::GraphOptimizationLevel;
use ort::value::Tensor;

use super::input::{letterbox, unrotate};
use super::output::{fuse_rotations, parse};
use crate::config::DetectConfig;
use crate::data::{Frame, Region};
use crate::error::{AppError, Result};

pub struct Detector {
    session: Session,
    input: usize,
    nms: f32,
    rotate_input: bool,
}

impl Detector {
    // Загрузка модели из cfg.model_path
    pub fn new(cfg: DetectConfig) -> Result<Self> {
        let session = session_builder()?
            .commit_from_file(&cfg.model_path)
            .map_err(|error| AppError::Detect(error.to_string()))?;
        Self::with_session(cfg, session)
    }

    pub(crate) fn from_bytes(cfg: DetectConfig, bytes: &[u8]) -> Result<Self> {
        let session = session_builder()?
            .commit_from_memory(bytes)
            .map_err(|error| AppError::Detect(error.to_string()))?;
        Self::with_session(cfg, session)
    }

    fn with_session(cfg: DetectConfig, session: Session) -> Result<Self> {
        let size = i64::from(cfg.input_size);
        let [input] = session.inputs() else {
            return Err(AppError::Detect("expected one model input".into()));
        };
        let [output] = session.outputs() else {
            return Err(AppError::Detect("expected one model output".into()));
        };
        if input
            .dtype()
            .tensor_shape()
            .is_none_or(|shape| **shape != [1, 3, size, size])
            || input.dtype().tensor_type() != Some(ort::value::TensorElementType::Float32)
            || output.dtype().tensor_type() != Some(ort::value::TensorElementType::Float32)
            || output
                .dtype()
                .tensor_shape()
                .is_none_or(|shape| !matches!(**shape, [1, _, 18] | [1, 17, _]))
        {
            return Err(AppError::Detect(
                "unexpected YOLO26 pose tensor contract".into(),
            ));
        }
        Ok(Self {
            session,
            input: cfg.input_size as usize,
            nms: cfg.nms_threshold,
            rotate_input: cfg.rotate_input,
        })
    }

    pub(crate) fn output_shape(&self) -> String {
        self.session.outputs()[0]
            .dtype()
            .tensor_shape()
            .unwrap()
            .iter()
            .map(i64::to_string)
            .collect::<Vec<_>>()
            .join("x")
    }

    /// Find quadrilateral candidates, preserving inference errors for the event log.
    pub fn find(&mut self, frame: &Frame, confidence: f32) -> Result<Vec<Region>> {
        let s = self.input;

        let (gray, scale, pad_x, pad_y) = letterbox(frame, s);

        if !self.rotate_input {
            return self.infer(&gray, confidence, scale, pad_x, pad_y);
        }

        let mut square = image::GrayImage::from_raw(s as u32, s as u32, gray)
            .ok_or_else(|| AppError::Detect("invalid letterbox size".into()))?;
        let mut regions = Vec::new();
        for turns in 0..4 {
            if turns > 0 {
                square = image::imageops::rotate90(&square);
            }
            let mut candidates = self.infer(square.as_raw(), confidence, 1.0, 0.0, 0.0)?;
            for region in &mut candidates {
                for point in &mut region.corners {
                    *point = unrotate(*point, s as f32, turns);
                    point.x = (point.x - pad_x) / scale;
                    point.y = (point.y - pad_y) / scale;
                }
            }
            regions.extend(candidates);
        }
        Ok(fuse_rotations(regions, self.nms))
    }

    fn infer(
        &mut self,
        gray: &[u8],
        confidence: f32,
        scale: f32,
        pad_x: f32,
        pad_y: f32,
    ) -> Result<Vec<Region>> {
        let s = self.input;
        let area = s * s;
        let mut data = vec![0f32; 3 * area];
        for i in 0..area {
            let v = gray[i] as f32 / 255.0;
            data[i] = v;
            data[area + i] = v;
            data[2 * area + i] = v;
        }

        let tensor = Tensor::from_array(([1usize, 3, s, s], data))
            .map_err(|e| AppError::Detect(e.to_string()))?;

        let outputs = self
            .session
            .run(ort::inputs![tensor])
            .map_err(|e| AppError::Detect(e.to_string()))?;

        let (shape, out) = outputs[0]
            .try_extract_tensor::<f32>()
            .map_err(|e| AppError::Detect(e.to_string()))?;

        parse(out, shape, confidence, self.nms, scale, pad_x, pad_y)
    }
}

fn session_builder() -> Result<ort::session::builder::SessionBuilder> {
    let builder = Session::builder().map_err(|error| AppError::Detect(error.to_string()))?;
    let builder = builder
        .with_execution_providers(providers())
        .map_err(|error| AppError::Detect(error.to_string()))?;
    builder
        .with_optimization_level(GraphOptimizationLevel::Level3)
        .map_err(|error| AppError::Detect(error.to_string()))
}

fn providers() -> Vec<ExecutionProviderDispatch> {
    vec![ort::ep::CPUExecutionProvider::default().build()]
}

// Названия провайдеров под платформу
pub fn accel_providers() -> Vec<&'static str> {
    vec!["cpu"]
}

// Преобразование вывода модели в адекватный формат
