"""Integration check for the CPU provider. Run with the recovery environment."""

import argparse
import asyncio
from contextlib import contextmanager
import json
from pathlib import Path
import socket
import subprocess
from uuid import uuid4

import cv2
import grpc
import numpy as np

from src import irec_pb2 as pb, irec_pb2_grpc as rpc
from src.pipeline import Pipeline
from src.server import IrecServicer, create_server

ROOT = Path(__file__).resolve().parents[1]


@contextmanager
def provider(python, port):
    process = subprocess.Popen([python, ROOT / "tools/triton_cpu.py", "--port", str(port)])
    try:
        yield process
    finally:
        if process.poll() is None:
            process.terminate()
            process.wait(timeout=45)


async def check(python):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    config = json.loads((ROOT / "config.json").read_text())
    config["model"].update(backend="triton", address=f"127.0.0.1:{port}")
    pipeline = Pipeline(config, str(ROOT))
    server = create_server(config["limits"])
    rpc.add_IrecServicer_to_server(IrecServicer(pipeline, concurrency=4), server)
    service_port = server.add_insecure_port("127.0.0.1:0")
    await server.start()
    crop = np.full((160, 160), 215, dtype=np.uint8)
    crop[20:140, 50:100] = 45
    image = cv2.imencode(".png", crop)[1].tobytes()

    async def call():
        request_id = str(uuid4())
        response = await stub.RecoveryImage(pb.RecoveryRequest(
            request_id=request_id, mime_type="image/png", image=image), timeout=5)
        mask = cv2.imdecode(np.frombuffer(response.image, np.uint8), 0)
        if (response.request_id != request_id or mask is None or mask.shape != (256, 256)
                or not np.isin(mask, [0, 255]).all()):
            raise RuntimeError("Bad recovery response")
        return mask

    async def ready(process):
        async with asyncio.timeout(35):
            while process.poll() is None:
                try:
                    return await call()
                except grpc.aio.AioRpcError as exc:
                    if exc.code() != grpc.StatusCode.UNAVAILABLE:
                        raise
                    await asyncio.sleep(0.5)
            raise RuntimeError("Triton exited before readiness")

    try:
        async with grpc.aio.insecure_channel(f"127.0.0.1:{service_port}") as channel:
            stub = rpc.IrecStub(channel)
            with provider(python, port) as first:
                before = await ready(first)
            try:
                await call()
            except grpc.aio.AioRpcError as exc:
                if exc.code() != grpc.StatusCode.UNAVAILABLE:
                    raise
            else:
                raise RuntimeError("Expected UNAVAILABLE during outage")
            with provider(python, port) as second:
                after = await ready(second)
            np.testing.assert_array_equal(before, after)
            print("Triton restart: OK, UNAVAILABLE, OK")
    finally:
        await server.stop(0)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("python", help="Python in the separate Triton CPU environment")
    asyncio.run(check(parser.parse_args().python))
