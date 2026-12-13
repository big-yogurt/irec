import asyncio
from time import perf_counter

import cv2
import numpy as np

from . import adaptive_grid
from .inference import Segmenter
from .journal import stage
from .preprocess import rgb_input, to_input
from .triton import TritonSegmenter
from .validation import validate


def _png(image: np.ndarray) -> bytes:
    if image.ndim == 3:
        encoded = cv2.imencode(".png", image)[1]
    else:
        encoded = cv2.imencode(".png", image)[1]
    return encoded.tobytes()


def _preview_from_tensor(tensor: np.ndarray) -> np.ndarray:
    sample = tensor[0]
    if sample.shape[0] == 3:
        gray = np.clip(sample.mean(axis=0) * 255.0, 0, 255).astype(np.uint8)
    else:
        gray = np.clip(sample[0] * 255.0, 0, 255).astype(np.uint8)
    return gray


def _estimated_grid(mask: np.ndarray, restored: np.ndarray) -> np.ndarray:
    overlay = cv2.cvtColor(restored, cv2.COLOR_GRAY2BGR) if restored.ndim == 2 else restored.copy()
    height, width = overlay.shape[:2]
    step = max(8, min(height, width) // 16)
    color = (0, 180, 255)
    for y in range(0, height, step):
        cv2.line(overlay, (0, y), (width - 1, y), color, 1)
    for x in range(0, width, step):
        cv2.line(overlay, (x, 0), (x, height - 1), color, 1)
    return overlay


class Pipeline:
    def __init__(self, config: dict, base: str):
        self._limits = config["limits"]
        model = config["model"]
        backend = model.get("backend", "onnx")
        if backend == "triton":
            self._segmenter = TritonSegmenter(model)
            self._prepare = rgb_input
        elif backend == "onnx":
            preprocessing = model.get("preprocessing", "clahe")
            if preprocessing not in ("clahe", "rgb"):
                raise ValueError("Expected clahe or rgb for ONNX preprocessing")
            self._segmenter = Segmenter(model, base)
            self._prepare = rgb_input if preprocessing == "rgb" else to_input
        else:
            raise ValueError("Unknown inference backend")

    async def process(self, data: bytes, mime: str, diagnostics: bool = False):
        with stage("validation"):
            img, ext = await asyncio.to_thread(validate, data, mime, self._limits)
        preprocess_ms = inference_ms = grid_ms = 0
        started = perf_counter()
        with stage("preprocessing"):
            tensor = await asyncio.to_thread(self._prepare, img)
        preprocess_ms = int((perf_counter() - started) * 1000)
        started = perf_counter()
        with stage("inference"):
            mask = await asyncio.to_thread(self._segmenter.segment, tensor)
        inference_ms = int((perf_counter() - started) * 1000)
        started = perf_counter()
        with stage("grid"):
            out = await asyncio.to_thread(adaptive_grid.reconstruct, mask)
        grid_ms = int((perf_counter() - started) * 1000)
        with stage("encoding"):
            ok, buf = await asyncio.to_thread(cv2.imencode, ext, out)
            if not ok:
                raise RuntimeError("Ошибка кодирования изображения")
            encoded = buf.tobytes()
        if not diagnostics:
            return encoded, mime, None
        trace = {
            "input_png": _png(img),
            "preprocess_png": _png(_preview_from_tensor(tensor)),
            "mask_png": _png(mask),
            "estimated_grid_png": _png(_estimated_grid(mask, out)),
            "output_png": encoded if ext.lower().endswith("png") else _png(out),
            "input_width": int(img.shape[1]),
            "input_height": int(img.shape[0]),
            "output_width": int(out.shape[1]),
            "output_height": int(out.shape[0]),
            "preprocess_ms": preprocess_ms,
            "inference_ms": inference_ms,
            "grid_ms": grid_ms,
            "grid_note": "Наложение сетки оценено по выходу reconstruct, это не внутренние ячейки модели.",
        }
        return encoded, mime, trace
