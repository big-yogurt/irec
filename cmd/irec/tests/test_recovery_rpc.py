import asyncio
import unittest

import grpc

from src import irec_pb2, irec_pb2_grpc
from src.inference import InferenceError
from src.server import IrecServicer, create_server
from src.validation import validate


class ControlledPipeline:
    def __init__(self):
        self.calls = []
        self.waiting = asyncio.Event()
        self.cancelled = asyncio.Event()

    async def process(self, image, mime, diagnostics=False):
        self.calls.append((image, mime))
        if image == b"wait":
            self.waiting.set()
            try:
                await asyncio.Future()
            finally:
                self.cancelled.set()
        if image.startswith(b"\x89PNG"):
            validate(image, mime, {"max_request_bytes": 1000, "max_image_pixels": 100})
        if image == b"fail":
            raise InferenceError("private runtime detail")
        return b"processed", mime, None


class RecoveryRpcTest(unittest.IsolatedAsyncioTestCase):
    async def asyncSetUp(self):
        self.pipeline = ControlledPipeline()
        server = create_server({"max_request_bytes": 1024})
        irec_pb2_grpc.add_IrecServicer_to_server(IrecServicer(self.pipeline, concurrency=4), server)
        port = server.add_insecure_port("127.0.0.1:0")
        await server.start()
        self.addAsyncCleanup(server.stop, 0)
        channel = grpc.aio.insecure_channel(f"127.0.0.1:{port}")
        self.addAsyncCleanup(channel.close)
        self.stub = irec_pb2_grpc.IrecStub(channel)

    def call(self, image=b"input", request_id="control-1", timeout_ms=0):
        request = irec_pb2.RecoveryRequest(
            image=image, mime_type="image/png", request_id=request_id,
            event_id=42, timeout_ms=timeout_ms,
        )
        return self.stub.RecoveryImage(request, timeout=2)

    async def test_echoes_id_and_preserves_legacy_wire_request(self):
        reply = await self.call()
        self.assertEqual((reply.request_id, reply.mime_type, reply.image),
                         ("control-1", "image/png", b"processed"))
        legacy = await self.call(request_id="")
        self.assertEqual((legacy.request_id, legacy.image), ("", b"processed"))

    async def test_timeout_cancels_wait_without_blocking_next_rpc(self):
        slow = self.call(image=b"wait", timeout_ms=400)
        await asyncio.wait_for(self.pipeline.waiting.wait(), timeout=1)
        self.assertEqual((await self.call(request_id="parallel")).request_id, "parallel")
        with self.assertRaises(grpc.aio.AioRpcError) as failed:
            await slow
        self.assertEqual(failed.exception.code(), grpc.StatusCode.DEADLINE_EXCEEDED)
        await asyncio.wait_for(self.pipeline.cancelled.wait(), timeout=1)

    async def test_rejects_bad_id_before_processing(self):
        with self.assertRaises(grpc.aio.AioRpcError) as failed:
            await self.call(request_id="invalid\nvalue")
        self.assertEqual(failed.exception.code(), grpc.StatusCode.INVALID_ARGUMENT)
        self.assertEqual(self.pipeline.calls, [])

    async def test_inference_error_has_safe_rpc_details(self):
        with self.assertRaises(grpc.aio.AioRpcError) as failed:
            await self.call(image=b"fail")
        self.assertEqual(failed.exception.code(), grpc.StatusCode.INTERNAL)
        self.assertEqual(failed.exception.details(), "Recovery inference failed")

    async def test_corrupt_png(self):
        with self.assertRaises(grpc.aio.AioRpcError) as failed:
            await self.call(image=b"\x89PNG\r\n\x1a\ninvalid")
        self.assertEqual(failed.exception.code(), grpc.StatusCode.DATA_LOSS)

    async def test_over_capacity(self):
        held = []
        try:
            for index in range(4):
                self.pipeline.waiting.clear()
                held.append(self.call(image=b"wait", request_id=str(index)))
                await asyncio.wait_for(self.pipeline.waiting.wait(), timeout=1)
            with self.assertRaises(grpc.aio.AioRpcError) as failed:
                await self.call()
            self.assertEqual(failed.exception.code(), grpc.StatusCode.RESOURCE_EXHAUSTED)
            self.assertEqual(len(self.pipeline.calls), 4)
        finally:
            for call in held:
                call.cancel()

    async def test_unavailable_required_store_and_reconnect(self):
        class Store:
            available = False

            async def record(self, call, status, image, mime):
                if not self.available:
                    raise ConnectionError("private storage detail")

        store = Store()
        server = create_server({"max_request_bytes": 1024})
        irec_pb2_grpc.add_IrecServicer_to_server(
            IrecServicer(self.pipeline, journal=store), server)
        port = server.add_insecure_port("127.0.0.1:0")
        await server.start()
        self.addAsyncCleanup(server.stop, 0)
        async with grpc.aio.insecure_channel(f"127.0.0.1:{port}") as channel:
            rpc = irec_pb2_grpc.IrecStub(channel).RecoveryImage
            request = irec_pb2.RecoveryRequest(image=b"input", mime_type="image/png")
            with self.assertRaises(grpc.aio.AioRpcError) as failed:
                await rpc(request, timeout=2)
            self.assertEqual(failed.exception.code(), grpc.StatusCode.UNAVAILABLE)
            self.assertNotIn("private", failed.exception.details())
            store.available = True
            self.assertEqual((await rpc(request, timeout=2)).image, b"processed")
