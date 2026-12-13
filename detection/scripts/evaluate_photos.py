"""Measure the Rust detector and reader on shortery/dm-codes Parquet splits."""

import argparse
import hashlib
import json
from pathlib import Path
import statistics
import shutil
import subprocess
from tempfile import TemporaryDirectory



def proportion(hits, n):
    if not n:
        return None
    z = 1.959963984540054
    p = hits / n
    center = (p + z * z / (2 * n)) / (1 + z * z / n)
    margin = z * (p * (1 - p) / n + z * z / (4 * n * n)) ** 0.5 / (1 + z * z / n)
    return dict(hits=hits, n=n, rate=p, wilson95=[max(0, center - margin), min(1, center + margin)])


def summarize(rows):
    matches, latencies = [], []
    total = wrong = oracle = retries = false_recoveries = invalid_geometry = 0
    missed_reference = failed_matching_crop = 0
    rejected = before_matches = valid_matches = 0
    for row in rows:
        predictions = row["regions"]
        discarded = row.get("rejected_iou", [])
        rejected += len(discarded)
        before_matches += (any(iou >= 0.5 for iou in discarded)
                           or any(p["iou"] >= 0.5 for p in predictions))
        valid_matches += any(p["iou"] >= 0.5 and not p["invalid_geometry"] for p in predictions)
        total += len(predictions)
        invalid_geometry += sum(p["invalid_geometry"] for p in predictions)
        wrong += sum(p["wrong"] for p in predictions)
        oracle += row["reference_exact"]
        retries += sum(p["retried"] for p in predictions)
        false_recoveries += sum(p["wrong_recovery"] for p in predictions)
        latencies.append(row["ms"])
        best = max(predictions, key=lambda p: p["iou"], default=None)
        if best is not None and best["iou"] >= 0.5:
            matches.append(best)
            if row["reference_exact"] and not best["exact"]:
                failed_matching_crop += 1
        elif row["reference_exact"]:
            missed_reference += 1
    # Background predictions and duplicate boxes are not separate marked parts.
    retried_matches = [p for p in matches if p["retried"]]
    n = len(rows)
    return dict(frames=n, precision=proportion(len(matches), total),
                recall=proportion(len(matches), n),
                rejected_by_edges=rejected,
                precision_before_edges=proportion(before_matches, total + rejected),
                recall_before_edges=proportion(before_matches, n),
                precision_valid_only=proportion(valid_matches, total - invalid_geometry),
                recall_valid_only=proportion(valid_matches, n),
                exact_on_matching_region=proportion(sum(p["exact"] for p in matches), n),
                exact_on_reference_crop=proportion(oracle, n),
                reference_exact_without_match=missed_reference,
                reference_exact_failed_on_match=failed_matching_crop,
                invalid_geometry=invalid_geometry, wrong_predictions=wrong, recovery_calls=retries, wrong_recovery=false_recoveries,
                additional_exact=sum(p["recovered"] for p in matches),
                recovery_on_matched_crops=proportion(
                    sum(p["recovered"] for p in retried_matches), len(retried_matches)),
                recovery_calls_without_match=retries - len(retried_matches),
                combined_exact=proportion(sum(p["recovered"] or p["exact"] for p in matches), n),
                mean_corner_error=statistics.mean(p["corner_error"] for p in matches) if matches else None,
                median_ms=statistics.median(latencies) if n else None)


def evaluate(path, args):
    import cv2
    import numpy as np
    import pyarrow.parquet as pq

    rows, values, names = [], set(), set()
    with TemporaryDirectory() as tmp:
        manifest = Path(tmp) / "input.jsonl"
        with manifest.open("w", encoding="utf-8") as requests:
            for batch in pq.ParquetFile(path).iter_batches(batch_size=8):
                for record in batch.to_pylist():
                    data = record["image"]["bytes"]
                    image = cv2.imdecode(np.frombuffer(data, np.uint8), cv2.IMREAD_GRAYSCALE)
                    if image is None:
                        raise ValueError(f"Undecodable photo {len(names)}")
                    h, w = image.shape
                    scale = min(1, 1024 / max(h, w))
                    size = (round(w * scale), round(h * scale))
                    gray = cv2.resize(image, size, interpolation=cv2.INTER_AREA)
                    corners = [[record[k][0] * size[0] / w, record[k][1] * size[1] / h]
                               for k in ("tl", "tr", "br", "bl")]
                    filename = Path(tmp) / f"{len(names)}.png"
                    if not cv2.imwrite(str(filename), gray):
                        raise OSError("Could not stage frame")
                    values.add(record["text"])
                    names.add(filename)
                    print(json.dumps(dict(path=str(filename), text=record["text"], corners=corners,
                                          export_prefix=str(filename) if args.export_failures else None)),
                          file=requests)
        with manifest.open("rb") as requests:
            command = ["target/release/examples/evaluate", args.model,
                       str(args.size), str(args.confidence), str(args.rotate_input).lower(), str(args.refine_edges).lower(),
                       str(args.target_size), str(args.crop_size)]
            if args.require_three_edges:
                command.append("--require-three-edges")
            if args.endpoint:
                command.extend([args.endpoint, str(args.ca)])
            output = subprocess.run(command, stdin=requests, stdout=subprocess.PIPE, check=True,
                                    timeout=args.timeout)
            rows = [json.loads(line) for line in output.stdout.splitlines()]
        if not rows or len(rows) != len(names):
            raise ValueError("Incomplete evaluation")
        if args.export_failures:
            export_failures(rows, manifest, args.export_failures)
        if args.mismatches:
            with manifest.open(encoding="utf-8") as source, args.mismatches.open("x", encoding="utf-8") as out:
                for index, (row, line) in enumerate(zip(rows, source, strict=True)):
                    for region in row["regions"]:
                        if region["observed"] is not None:
                            print(json.dumps(dict(index=index, expected=json.loads(line)["text"],
                                                  **region)), file=out)
    return dict(split=path.stem, distinct_labels=len(values),
                sha256=hashlib.sha256(path.read_bytes()).hexdigest(), **summarize(rows))


def export_failures(rows, manifest, directory):
    directory.mkdir(parents=True, exist_ok=False, mode=0o700)
    controls = []
    with manifest.open(encoding="utf-8") as source:
        for index, (row, line) in enumerate(zip(rows, source, strict=True)):
            regions = row["regions"]
            if not regions:
                continue
            best = max(range(len(regions)), key=lambda k: regions[k]["iou"])
            region = regions[best]
            if region["iou"] < 0.5 or region["invalid_geometry"] or region["exact"] or region["wrong"]:
                continue
            sample = json.loads(line)
            name = f"sample-{index}.png"
            shutil.copyfile(f"{sample['export_prefix']}-{best}.png", directory / name)
            controls.append(dict(id=str(index), file=name, expected_hex=sample["text"].encode().hex(),
                                 defect="unknown", part_id=None))
    (directory / "controls.json").write_text(json.dumps(controls, indent=2) + "\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("photos", type=Path, nargs="+")
    parser.add_argument("--model", default="runs/demo-ecc200/best.onnx")
    parser.add_argument("--size", type=int, default=160)
    parser.add_argument("--refine-edges", action="store_true", help="Fit symbol borders on the original frame")
    parser.add_argument("--require-three-edges", action="store_true", help="Require contrast on three refined sides")
    parser.add_argument("--rotate-input", action="store_true", help="Merge predictions from all four rotations")
    parser.add_argument("--target-size", type=int, default=0, help="Preprocessing long side, 0 to disable resizing")
    parser.add_argument("--crop-size", type=int, default=128, help="Rectified side before padding")
    parser.add_argument("--confidence", type=float, default=0.30)
    parser.add_argument("--endpoint", help="Optional trusted TLS recovery endpoint")
    parser.add_argument("--ca", type=Path)
    parser.add_argument("--export-failures", type=Path, help="New private directory for unreadable matching crops")
    parser.add_argument("--mismatches", type=Path, help="Local JSONL with mismatched labels")
    parser.add_argument("--timeout", type=int, default=600, help="Maximum seconds per split")
    args = parser.parse_args()
    if args.require_three_edges and not args.refine_edges:
        parser.error("--require-three-edges requires --refine-edges")
    if bool(args.endpoint) != bool(args.ca):
        parser.error("--endpoint and --ca must be specified together")
    if (args.mismatches or args.export_failures) and len(args.photos) != 1:
        parser.error("Export only one split at a time")
    result = dict(model_sha256=hashlib.sha256(Path(args.model).read_bytes()).hexdigest(),
                  input_size=args.size, threshold=args.confidence,
                  target_size=args.target_size, crop_size=args.crop_size, rotate_input=args.rotate_input,
                  refine_edges=args.refine_edges, require_three_edges=args.require_three_edges,
                  splits=[evaluate(path, args) for path in args.photos])
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
