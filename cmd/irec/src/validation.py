import cv2
import numpy as np


_EXT = {
    "image/webp": ".webp",
    "image/png": ".png",
    "image/jpeg": ".jpg",
}

_MAGIC = {
    "image/webp": lambda data: data[:4] == b"RIFF" and data[8:12] == b"WEBP",
    "image/png": lambda data: data.startswith(b"\x89PNG\r\n\x1a\n"),
    "image/jpeg": lambda data: data.startswith(b"\xff\xd8\xff"),
}


class InvalidInput(Exception):
    pass


class CorruptImage(InvalidInput):
    pass


def validate(data: bytes, mime: str, limits: dict) -> tuple[np.ndarray, str]:
    ext = _EXT.get(mime)
    if ext is None:
        raise InvalidInput("Формат изображения не поддерживается")
    if len(data) > limits["max_request_bytes"]:
        raise InvalidInput("Превышен максимальный размер запроса")
    if not _MAGIC[mime](data):
        raise CorruptImage("Содержимое не соответствует MIME-типу")

    try:
        img = cv2.imdecode(np.frombuffer(data, np.uint8), cv2.IMREAD_COLOR)
    except cv2.error as exc:
        raise CorruptImage("Невозможно декодировать изображение") from exc
    if img is None:
        raise CorruptImage("Невозможно декодировать изображение")
    if img.shape[0] * img.shape[1] > limits["max_image_pixels"]:
        raise InvalidInput("Превышен максимальный размер изображения")
    return img, ext
