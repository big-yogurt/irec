"""Generate synthetic RTSP frames for the CONTROL-001 recovery check."""

import argparse
from itertools import product
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

import cv2
import numpy as np


CODE = "CONTROL-001"
CELL = 12
FRAME = 160
VARIANTS = ((0, "square", 4), (5, "square", 4), (10, "circle", 4),
            (10, "circle", 6), (10, "square", 4), (20, "circle", 4),
            (20, "circle", 6), (20, "square", 4))


def pattern(modules: np.ndarray, margin: int, shape: str, radius: int) -> np.ndarray:
    height, width = modules.shape
    raster = np.full((height * CELL, width * CELL), 255, dtype=np.uint8)
    for row, col in np.argwhere(modules == 0):
        x, y = int(col) * CELL + CELL // 2, int(row) * CELL + CELL // 2
        if shape == "circle":
            cv2.circle(raster, (x, y), radius, 0, -1)
        else:
            cv2.rectangle(raster, (x - radius, y - radius),
                          (x + radius - 1, y + radius - 1), 0, -1)
    return cv2.copyMakeBorder(raster, margin, margin, margin, margin,
                              cv2.BORDER_CONSTANT, value=240)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    if any(args.output.iterdir()):
        parser.error("output directory must be empty")

    with TemporaryDirectory() as working:
        path = Path(working) / "modules.png"
        subprocess.run(["zint", "-b", "DATAMATRIX", "--square", "--scale=0.5",
                        "-d", CODE, "-o", str(path)], check=True)
        modules = cv2.imread(str(path), cv2.IMREAD_GRAYSCALE)
        if modules is None:
            raise OSError("could not read generated ECC 200 modules")

    for index, (side, variant) in enumerate(product((76, 82), VARIANTS)):
        raster = pattern(modules, *variant)
        symbol = cv2.resize(raster, (side, side), interpolation=cv2.INTER_AREA)
        frame = np.full((FRAME, FRAME), 240, dtype=np.uint8)
        offset = (FRAME - side) // 2
        frame[offset:offset + side, offset:offset + side] = symbol
        path = args.output / f"{index:05}.png"
        if not cv2.imwrite(str(path), frame):
            raise OSError(f"could not write {path}")


if __name__ == "__main__":
    main()
