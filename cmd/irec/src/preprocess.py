import cv2
import numpy as np


SIZE = 256
PAD = 255


def to_input(img: np.ndarray) -> np.ndarray:
    gray = cv2.cvtColor(img, cv2.COLOR_BGR2GRAY)
    gray = cv2.createCLAHE(clipLimit=2.0, tileGridSize=(8, 8)).apply(gray)

    h, w = gray.shape
    scale = SIZE / max(h, w)
    nh = max(1, round(h * scale))
    nw = max(1, round(w * scale))
    interp = cv2.INTER_AREA if scale < 1 else cv2.INTER_LINEAR
    resized = cv2.resize(gray, (nw, nh), interpolation=interp)

    canvas = np.full((SIZE, SIZE), PAD, dtype=np.uint8)
    y0 = (SIZE - nh) // 2
    x0 = (SIZE - nw) // 2
    canvas[y0:y0 + nh, x0:x0 + nw] = resized

    tensor = np.repeat(canvas[None, ...], 3, axis=0).astype(np.float32) / 255.0
    return tensor[None, ...]


def rgb_input(img: np.ndarray) -> np.ndarray:
    rgb = cv2.cvtColor(img, cv2.COLOR_BGR2RGB)
    resized = cv2.resize(rgb, (SIZE, SIZE), interpolation=cv2.INTER_LINEAR)
    return np.ascontiguousarray(resized.transpose(2, 0, 1)[None], dtype=np.float32) / 255.0
