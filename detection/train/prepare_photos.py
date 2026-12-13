"""Adapt the public validation split only. Keep the public test split out of training."""

import argparse
from hashlib import sha256
from pathlib import Path

import cv2
import numpy as np
import pyarrow.parquet as pq


def label(record, width, height):
    points = np.array([record[k] for k in ("tl", "tr", "br", "bl")], dtype=float)
    delta = points - points.mean(axis=0)
    points = points[np.argsort(np.arctan2(delta[:, 1], delta[:, 0]))]
    points = np.roll(points, -np.argmin(points.sum(axis=1)), axis=0)
    points /= [width, height]
    if not ((points >= 0) & (points <= 1)).all():
        raise ValueError("Annotation outside photo")
    low, high = points.min(axis=0), points.max(axis=0)
    values = [0, *((low + high) / 2), *(high - low)]
    for x, y in points:
        values.extend((x, y, 2))
    return " ".join(map(str, values)) + "\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("validation", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    digest = sha256(args.validation.read_bytes()).hexdigest()
    if digest != "80f71dfc36a07a87603625d8547e761f342c463fa33fb0c4ebde139f5203d0d5":
        parser.error("Expected the pinned validation split of shortery/dm-codes")
    root = args.output.resolve()
    root.mkdir(parents=True, exist_ok=False)
    data = pq.ParquetFile(args.validation)
    groups = sorted(set(data.read(columns=["text"])["text"].to_pylist()),
                    key=lambda value: sha256(value.encode()).digest())
    holdout = set(groups[:4])
    count = {"train": 0, "val": 0}
    for split in count:
        for folder in ("images", "labels"):
            (root / folder / split).mkdir(parents=True)
    for batch in data.iter_batches(batch_size=8):
        for row in batch.to_pylist():
            split = "val" if row["text"] in holdout else "train"
            image = cv2.imdecode(np.frombuffer(row["image"]["bytes"], np.uint8), 0)
            h, w = image.shape
            name = str(count[split])
            size = (round(w * 640 / max(h, w)), round(h * 640 / max(h, w)))
            resized = cv2.resize(image, size, interpolation=cv2.INTER_AREA)
            if not cv2.imwrite(str(root / "images" / split / f"{name}.png"), resized):
                raise OSError("Could not save training photo")
            (root / "labels" / split / f"{name}.txt").write_text(label(row, w, h))
            count[split] += 1
    (root / "dataset.yaml").write_text(
        f"path: {root}\ntrain: images/train\nval: images/val\nnames: [data_matrix]\nkpt_shape: [4, 3]\n")
    print(count)


if __name__ == "__main__":
    main()
