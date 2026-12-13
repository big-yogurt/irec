"""Appendix A comparison using the same external decoder for A, B and C."""

import argparse
from datetime import datetime, timezone
from hashlib import sha256
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
from time import perf_counter
from uuid import uuid4

import cv2
import grpc
import numpy as np

from src import adaptive_grid, irec_pb2 as pb, irec_pb2_grpc as rpc
from src.preprocess import rgb_input
from src.inference import InferenceError
from src.triton import ProviderUnavailable, TritonSegmenter
from src.validation import validate


def classify(value, expected):
    if value is None:
        return "unreadable"
    return "exact" if value == expected else "mismatch"


def summarize(rows):
    main = [r for r in rows if r["expected_hex"] is not None]
    negative = [r for r in rows if r["expected_hex"] is None]
    exact = {stage: sum(r[stage]["result"] == "exact" for r in main) for stage in "ABC"}
    wrong = sum(any(r[s]["result"] == "mismatch" for s in "ABC") for r in rows)
    parts = {r["part_id"] for r in main if r["part_id"]}
    primary_reads = sum(r["A"]["hex"] is not None for r in main)
    return dict(main=len(main), negative=len(negative), exact=exact, distinct_parts=len(parts),
                complete_series=(len(main) == len(parts) == 100 and len(negative) == 20
                                 and not primary_reads and all(r["defect"] != "unknown" for r in main)),
                gained=sum(r["C"]["result"] == "exact" and r["B"]["result"] != "exact"
                           for r in main if r["mask_status"] == "OK" and r["status"] == "OK"),
                lost=sum(r["B"]["result"] == "exact" and r["C"]["result"] != "exact"
                         for r in main if r["mask_status"] == "OK" and r["status"] == "OK"),
                grid_delta=exact["C"] - exact["B"], mismatched_samples=wrong,
                technical_failures=sum(r["status"] != "OK" for r in rows),
                mask_failures=sum(r["mask_status"] != "OK" for r in rows),
                negative_reads=sum(any(r[s]["hex"] is not None for s in "ABC") for r in negative),
                primary_reads=primary_reads)


def load_controls(manifest, negative_dir):
    records = json.loads(manifest.read_text())
    for item in records:
        path = (manifest.parent / item["file"]).resolve(strict=True)
        if not path.is_relative_to(manifest.parent.resolve()):
            raise ValueError("Crop path outside manifest directory")
        expected = bytes.fromhex(item["expected_hex"]).hex()
        if not expected or not item["id"] or not item["defect"]:
            raise ValueError("Missing reference, identifier or defect")
        yield item, path, expected
    for i in range(20):
        item = dict(id=f"negative-{i:02}", part_id=None, defect="no-code")
        yield item, negative_dir / f"{i:02}.png", None


def recover(stub, data):
    uid = str(uuid4())
    request = pb.RecoveryRequest(image=data, mime_type="image/png", request_id=uid)
    start = perf_counter()
    try:
        reply = stub.RecoveryImage(request, timeout=5)
        status = "OK"
    except grpc.RpcError as exc:
        reply, status = None, exc.code().name
    elapsed = (perf_counter() - start) * 1000
    mask = None
    if reply is not None:
        if reply.request_id == uid and reply.mime_type == "image/png":
            mask = cv2.imdecode(np.frombuffer(reply.image, np.uint8), cv2.IMREAD_GRAYSCALE)
        if mask is None or mask.shape != (256, 256) or not np.isin(mask, [0, 255]).all():
            mask, status = None, "INVALID_RESPONSE"
    return mask, dict(request_id=uid, duration_ms=elapsed, status=status, mime="image/png")


def measure(args, config, stub, directory):
    provider = TritonSegmenter(config["model"])
    ids, hashes = set(), set()
    for item, path, expected in load_controls(args.manifest, args.negatives):
        data = path.read_bytes()
        digest = sha256(data).hexdigest()
        if item["id"] in ids or digest in hashes:
            raise ValueError("Duplicate sample identifier or file")
        ids.add(item["id"])
        hashes.add(digest)
        image, _ = validate(data, "image/png", config["limits"])
        try:
            mask = provider.segment(rgb_input(image))
            mask_status = "OK"
        except (InferenceError, ProviderUnavailable) as exc:
            mask, mask_status = None, type(exc).__name__
        fixed, metadata = recover(stub, data)
        if mask is not None and fixed is not None:
            if not np.array_equal(fixed, adaptive_grid.reconstruct(mask)):
                raise ValueError("Service result differs from reconstruction of the measured mask")
        paths = {}
        for stage, pixels in zip("ABC", [image, mask, fixed], strict=True):
            if pixels is None:
                continue
            target = directory / f"{stage}.png"
            if not cv2.imwrite(str(target), pixels):
                raise OSError("Could not stage image")
            paths[stage] = str(target)
        result = subprocess.run([args.reader], input="\n".join(paths.values()) + "\n",
                                text=True, capture_output=True, check=True, timeout=15)
        values = [json.loads(line) for line in result.stdout.splitlines()]
        if len(values) != len(paths):
            raise ValueError("Incomplete decoder response")
        decoded = dict(zip(paths, values, strict=True))
        stages = {s: dict(hex=decoded.get(s), result=classify(decoded.get(s), expected)) for s in "ABC"}
        yield dict(id=item["id"], part_id=item.get("part_id"), defect=item["defect"],
                   expected_hex=expected, sha256=digest, mask_status=mask_status, **metadata, **stages)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("config", "reader", "manifest", "negatives", "ca", "output"):
        parser.add_argument(name, type=Path)
    for name in ("endpoint", "series", "service-version", "stand"):
        parser.add_argument("--" + name, required=True)
    args = parser.parse_args()
    config = json.loads(args.config.read_text())
    if config["model"]["backend"] != "triton":
        parser.error("Must use the same Triton provider as recovery")
    credentials = grpc.ssl_channel_credentials(args.ca.read_bytes())
    args.output.mkdir(mode=0o700, parents=True, exist_ok=False)
    rows = []
    with grpc.secure_channel(args.endpoint, credentials) as channel, TemporaryDirectory() as tmp:
        with (args.output / "samples.jsonl").open("x") as out:
            for row in measure(args, config, rpc.IrecStub(channel), Path(tmp)):
                rows.append(row)
                print(json.dumps(dict(series=args.series, **row)), file=out, flush=True)
    summary = summarize(rows)
    report = dict(series=args.series, generated_at=datetime.now(timezone.utc).isoformat(),
                  stand=args.stand, service_version=args.service_version,
                  reader_sha256=sha256(args.reader.read_bytes()).hexdigest(),
                  model=config["model"]["name"], version=config["model"]["version"],
                  config_sha256=sha256(args.config.read_bytes()).hexdigest(), **summary)
    (args.output / "summary.json").write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps(summary))


if __name__ == "__main__":
    main()
