"""Extract 20 disjoint-from-label photo crops for the negative_controls example."""

import argparse
import hashlib
import json
from pathlib import Path

import cv2
import numpy as np
import pyarrow.parquet as pq

TEST_SHA256 = "3793627adecfe86b9fd68b0dc0cebf68e35b1ef048e1cd1c3442942563bc95fc"


def background(record):
    encoded = np.frombuffer(record["image"]["bytes"], np.uint8)
    gray = cv2.imdecode(encoded, cv2.IMREAD_GRAYSCALE)
    h, w = gray.shape
    corners = np.array([record[key] for key in ("tl", "tr", "br", "bl")])
    left, top = corners.min(axis=0)
    right, bottom = corners.max(axis=0)
    side = min(h, w) // 4
    gap = side // 4
    candidates = []
    for y in (0, h - side):
        for x in (0, w - side):
            if (x + side + gap <= left or x >= right + gap
                    or y + side + gap <= top or y >= bottom + gap):
                patch = gray[y:y + side, x:x + side]
                crop = cv2.resize(patch, (160, 160), interpolation=cv2.INTER_AREA)
                candidates.append((crop, [x, y, side]))
    return max(candidates, key=lambda pair: pair[0].std(), default=None)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("test", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    if hashlib.sha256(args.test.read_bytes()).hexdigest() != TEST_SHA256:
        parser.error("Expected the pinned shortery/dm-codes test split")
    args.output.mkdir(parents=True, exist_ok=False)
    seen, manifest = set(), []
    index = -1
    for batch in pq.ParquetFile(args.test).iter_batches(batch_size=8):
        for record in batch.to_pylist():
            index += 1
            if record["text"] in seen:
                continue
            result = background(record)
            if result is None:
                continue
            crop, box = result
            name = f"{len(manifest):02}.png"
            if not cv2.imwrite(str(args.output / name), crop):
                raise OSError(f"Could not write {name}")
            manifest.append(dict(file=name, index=index, xy_side=box))
            seen.add(record["text"])
            if len(manifest) == 20:
                (args.output / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
                return
    raise ValueError("Insufficient independent label groups")


if __name__ == "__main__":
    main()
