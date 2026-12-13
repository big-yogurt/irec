import asyncio

import cv2

from . import adaptive_grid
from .inference import Segmenter
from .journal import stage
from .preprocess import rgb_input, to_input
from .triton import TritonSegmenter
from .validation import validate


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

    async def process(self, data: bytes, mime: str) -> tuple[bytes, str]:
        with stage("validation"):
            img, ext = await asyncio.to_thread(validate, data, mime, self._limits)
        with stage("preprocessing"):
            tensor = await asyncio.to_thread(self._prepare, img)
        with stage("inference"):
            mask = await asyncio.to_thread(self._segmenter.segment, tensor)
        with stage("grid"):
            out = await asyncio.to_thread(adaptive_grid.reconstruct, mask)
        with stage("encoding"):
            ok, buf = await asyncio.to_thread(cv2.imencode, ext, out)
            if not ok:
                raise RuntimeError("Ошибка кодирования изображения")
            return buf.tobytes(), mime
