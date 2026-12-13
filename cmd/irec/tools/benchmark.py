"""Benchmark an already running TLS recovery server with a directory of input PNGs."""

import argparse
import asyncio
import json
from pathlib import Path
from time import perf_counter
from uuid import uuid4

import cv2
import grpc
import numpy as np

from src import irec_pb2 as pb, irec_pb2_grpc as rpc


async def run(args):
    inputs = [p.read_bytes() for p in sorted(args.frames.glob("*.png"))]
    if not inputs:
        raise ValueError("No PNG files")
    credentials = grpc.ssl_channel_credentials(
        root_certificates=args.ca.read_bytes(),
        private_key=args.key.read_bytes() if args.key else None,
        certificate_chain=args.cert.read_bytes() if args.cert else None)
    async with grpc.aio.secure_channel(args.endpoint, credentials) as channel:
        stub = rpc.IrecStub(channel)

        async def sample(index):
            request_id = str(uuid4())
            request = pb.RecoveryRequest(image=inputs[index % len(inputs)], mime_type="image/png",
                                         request_id=request_id, timeout_ms=5000)
            started = perf_counter()
            result = await stub.RecoveryImage(request, timeout=5)
            elapsed = (perf_counter() - started) * 1000
            if result.request_id != request_id or result.mime_type != "image/png":
                raise ValueError("Response correlation or MIME mismatch")
            mask = cv2.imdecode(np.frombuffer(result.image, np.uint8), 0)
            if mask is None or mask.shape != (256, 256) or not np.isin(mask, [0, 255]).all():
                raise ValueError("Invalid binary mask")
            return elapsed

        timings = []
        for start in range(0, 120, 4):
            timings.extend(await asyncio.gather(*(sample(i) for i in range(start, start + 4))))
        median, p95, maximum = np.percentile(timings[20:], [50, 95, 100])
        print(json.dumps(dict(inputs=len(inputs), warmup=20, samples=100, parallelism=4,
                              median_ms=median, p95_ms=p95, maximum_ms=maximum)))
        if p95 > 500:
            raise SystemExit(1)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("frames", type=Path)
    parser.add_argument("--endpoint", required=True)
    parser.add_argument("--ca", type=Path, required=True)
    parser.add_argument("--cert", type=Path)
    parser.add_argument("--key", type=Path)
    options = parser.parse_args()
    if bool(options.key) != bool(options.cert):
        parser.error("--cert and --key must be used together")
    asyncio.run(run(options))
