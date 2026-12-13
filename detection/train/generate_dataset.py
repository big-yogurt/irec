#!/usr/bin/env python3
"""Generate a reproducible synthetic YOLO pose dataset with decodable ECC 200 symbols."""

import argparse
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

import cv2
import numpy as np


def make_symbol(payload: str, output: Path) -> np.ndarray:
    subprocess.run(
        ["zint", "-b", "DATAMATRIX", "--square", "--scale=4", "-d", payload, "-o", str(output)],
        check=True,
    )
    symbol = cv2.imread(str(output), cv2.IMREAD_GRAYSCALE)
    if symbol is None:
        raise RuntimeError(f"Unable to read generated symbol {output}")
    return symbol


def render(symbol: np.ndarray, size: int, rng: np.random.Generator):
    background = rng.normal(0, 3, (size, size))
    background += rng.uniform(125, 190) + np.linspace(-22, 22, size)[:, None]
    for _ in range(8):
        start = tuple(int(value) for value in rng.integers(0, size, size=2))
        end = tuple(int(value) for value in rng.integers(0, size, size=2))
        cv2.line(background, start, end, float(rng.uniform(90, 215)), 1)

    side = rng.uniform(0.26, 0.56) * size
    angle = rng.uniform(-0.65, 0.65)
    center = rng.uniform(0.44, 0.56, 2) * size
    rotation = np.array([[np.cos(angle), -np.sin(angle)], [np.sin(angle), np.cos(angle)]])
    corners = np.array([[-1, -1], [1, -1], [1, 1], [-1, 1]]) * (side / 2)
    corners = (corners @ rotation.T + center + rng.uniform(-0.06, 0.06, (4, 2)) * side)
    height, width = symbol.shape
    src = np.float32([[0, 0], [width - 1, 0], [width - 1, height - 1], [0, height - 1]])
    transform = cv2.getPerspectiveTransform(src, corners.astype(np.float32))
    # Composite only the dark modules. The background provides the quiet zone.
    mask = cv2.warpPerspective(1.0 - symbol.astype(np.float32) / 255, transform, (size, size))
    image = background * (1 - 0.86 * mask)
    return np.clip(image, 0, 255).astype(np.uint8), corners


def generate(output: Path, count: int, size: int, seed: int) -> None:
    output.mkdir(parents=True, exist_ok=True)
    if any(output.iterdir()):
        raise ValueError(f"Output directory must be empty: {output}")
    rng = np.random.default_rng(seed)
    splits = ("train", "val", "test")
    for split in splits:
        (output / "images" / split).mkdir(parents=True)
        (output / "labels" / split).mkdir(parents=True)

    with TemporaryDirectory() as working_dir:
        symbol_path = Path(working_dir) / "symbol.png"
        for index in range(count):
            split = splits[(index % 10 == 0) + 2 * (index % 10 == 1)]
            payload = f"DM-{seed:04}-{index:06}"
            symbol = make_symbol(payload, symbol_path)
            image, corners = render(symbol, size, rng)
            image_path = output / "images" / split / f"{payload}.png"
            if not cv2.imwrite(str(image_path), image):
                raise OSError(f"Could not write {image_path}")

            points = corners / size
            minimum, maximum = points.min(axis=0), points.max(axis=0)
            center = (minimum + maximum) / 2
            box_size = maximum - minimum
            values = [*center, *box_size]
            for x, y in points:
                values.extend((x, y, 2))
            label = "0 " + " ".join(f"{value:.6g}" for value in values)
            (output / "labels" / split / f"{payload}.txt").write_text(label + "\n")

    (output / "dataset.yaml").write_text(
        "train: images/train\nval: images/val\ntest: images/test\n"
        "names: [data_matrix]\nkpt_shape: [4, 3]\n"
    )


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--count", type=int, default=500)
    parser.add_argument("--size", type=int, default=256)
    parser.add_argument("--seed", type=int, default=42)
    args = parser.parse_args()
    if args.count < 10 or args.size < 64 or args.seed < 0:
        parser.error("Use --count >= 10, --size >= 64 and --seed >= 0")
    generate(args.out, args.count, args.size, args.seed)


if __name__ == "__main__":
    main()
