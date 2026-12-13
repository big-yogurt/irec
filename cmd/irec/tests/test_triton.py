import unittest

import cv2
import grpc
import numpy as np
from tritonclient.grpc import service_pb2 as pb, service_pb2_grpc as rpc

from src.inference import InferenceError
from src.pipeline import Pipeline
from src.triton import ProviderUnavailable


class Model(rpc.GRPCInferenceServiceServicer):
    ready = False
    fail = False
    version = "17"
    payload = bytes([1]) * 65536

    async def ModelReady(self, request, context):
        return pb.ModelReadyResponse(ready=self.ready and request.version == "17")

    async def ModelInfer(self, request, context):
        if self.fail:
            await context.abort(grpc.StatusCode.INTERNAL, "model failure")
        self.request = request
        response = pb.ModelInferResponse(model_name=request.model_name, model_version=self.version)
        response.outputs.add(name="mask", datatype="UINT8", shape=[1, 1, 256, 256])
        response.raw_output_contents.append(self.payload)
        return response


class ProtocolTest(unittest.IsolatedAsyncioTestCase):
    async def test_unavailable_error_and_recovery(self):
        server = grpc.aio.server()
        model = Model()
        rpc.add_GRPCInferenceServiceServicer_to_server(model, server)
        port = server.add_insecure_port("127.0.0.1:0")
        await server.start()
        self.addAsyncCleanup(server.stop, 0)
        config = {
            "limits": {"max_request_bytes": 2048, "max_image_pixels": 1024},
            "model": {"backend": "triton", "name": "unet", "version": "17",
                      "input_name": "rgb", "output_name": "mask",
                      "address": f"127.0.0.1:{port}"},
        }
        pipeline = Pipeline(config, ".")
        image = np.full((10, 20, 3), [0, 0, 255], np.uint8)
        data = cv2.imencode(".png", image)[1].tobytes()
        with self.assertRaises(ProviderUnavailable):
            await pipeline.process(data, "image/png")
        model.ready = model.fail = True
        with self.assertRaises(InferenceError):
            await pipeline.process(data, "image/png")
        model.fail = False
        model.version = "18"
        with self.assertRaisesRegex(InferenceError, "version"):
            await pipeline.process(data, "image/png")
        model.version = "17"
        for payload in (b"", b"truncated"):
            model.payload = payload
            with self.assertRaises(InferenceError):
                await pipeline.process(data, "image/png")
        model.payload = Model.payload
        result, mime, _ = await pipeline.process(data, "image/png")
        self.assertEqual(mime, "image/png")
        self.assertTrue(np.all(cv2.imdecode(np.frombuffer(result, np.uint8), 0) == 255))
        self.assertEqual(model.request.model_version, "17")
        tensor = np.frombuffer(model.request.raw_input_contents[0], np.float32)
        self.assertEqual(list(model.request.inputs[0].shape), [1, 3, 256, 256])
        np.testing.assert_array_equal(tensor.reshape(3, -1)[:, 0], [1, 0, 0])
