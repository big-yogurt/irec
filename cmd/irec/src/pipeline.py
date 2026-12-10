import asyncio

import cv2

from . import adaptive_grid
from .inference import Segmenter
from .preprocess import to_input
from .validation import validate


class Pipeline:
    def __init__(self, config: dict, base: str):
        self._limits = config["limits"]
        self._segmenter = Segmenter(config["model"], base)

    async def process(self, data: bytes, mime: str) -> tuple[bytes, str]:
        img, ext = await asyncio.to_thread(validate, data, mime, self._limits)
        tensor = await asyncio.to_thread(to_input, img)
        mask = await asyncio.to_thread(self._segmenter.segment, tensor)
        out = await asyncio.to_thread(adaptive_grid.reconstruct, mask)
        ok, buf = await asyncio.to_thread(cv2.imencode, ext, out)
        if not ok:
            raise RuntimeError("Ошибка кодирования изображения")
        return buf.tobytes(), mime
