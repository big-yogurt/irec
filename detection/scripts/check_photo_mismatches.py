"""Cross-check exported mismatches with ZXing-C++ without printing payloads."""

import argparse
from collections import Counter, defaultdict
import json
from pathlib import Path

import cv2
import numpy as np
import pyarrow.parquet as pq
import zxingcpp


def decoded_payloads(record):
    image = cv2.imdecode(np.frombuffer(record["image"]["bytes"], np.uint8), cv2.IMREAD_GRAYSCALE)
    if image is None:
        raise ValueError("Unreadable input image")
    corners = np.float32([record[k] for k in ("tl", "tr", "br", "bl")])
    target = np.float32([[32, 32], [287, 32], [287, 287], [32, 287]])
    transform = cv2.getPerspectiveTransform(corners, target)
    crop = cv2.warpPerspective(image, transform, (320, 320))
    small = cv2.resize(crop, (128, 128), interpolation=cv2.INTER_AREA)
    return {code.bytes for view in (image, crop, small)
            for code in zxingcpp.read_barcodes(view, formats=zxingcpp.DataMatrix)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("photos", type=Path)
    parser.add_argument("mismatches", type=Path)
    args = parser.parse_args()
    pending = defaultdict(list)
    with args.mismatches.open(encoding="utf-8") as source:
        for line in source:
            entry = json.loads(line)
            pending[entry["index"]].append(entry)
    counts = Counter()
    batches = pq.ParquetFile(args.photos).iter_batches(batch_size=8)
    for index, record in enumerate(row for batch in batches for row in batch.to_pylist()):
        entries = pending.pop(index, [])
        if not entries:
            continue
        if any(e["expected"] != record["text"] for e in entries):
            parser.error(f"Reference mismatch at row {index}")
        values = decoded_payloads(record)
        for entry in entries:
            observed = entry["observed"].encode()
            expected = entry["expected"].encode()
            if not values:
                verdict = "unreadable"
            elif len(values) > 1:
                verdict = "ambiguous"
            elif observed in values:
                verdict = "observed"
            elif expected in values:
                verdict = "reference"
            else:
                verdict = "other"
            counts[verdict] += 1
            if observed.count(b"\x1d") == 1 and observed.replace(b"\x1d", b"") == expected:
                counts["one_extra_gs"] += 1
    if pending:
        parser.error("Mismatch index outside photo split")
    print(json.dumps(counts, sort_keys=True))


if __name__ == "__main__":
    main()
