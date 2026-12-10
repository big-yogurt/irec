import asyncio

import grpc
import numpy as np
import tritonclient.grpc.aio as grpcclient
from tritonclient.utils import InferenceServerException


class InferenceError(Exception):
    pass


class Segmenter:
    def __init__(self, config: dict):
        self._config = config
        self._client = grpcclient.InferenceServerClient(url=config["url"])

    async def segment(self, tensor: np.ndarray) -> np.ndarray:
        inputs = grpcclient.InferInput(
            self._config["input_name"], tensor.shape, "FP32"
        )
        inputs.set_data_from_numpy(tensor)
        outputs = grpcclient.InferRequestedOutput(self._config["output_name"])
        try:
            response = await asyncio.wait_for(
                self._client.infer(
                    model_name=self._config["model_name"],
                    model_version=self._config["model_version"],
                    inputs=[inputs],
                    outputs=[outputs],
                ),
                timeout=self._config["timeout_s"],
            )
        except asyncio.TimeoutError as e:
            raise InferenceError("Таймаут инференса") from e
        except (grpc.RpcError, InferenceServerException) as e:
            detail = e.details() if isinstance(e, grpc.RpcError) else str(e)
            raise InferenceError(f"Ошибка Triton: {detail}") from e

        logits = response.as_numpy(self._config["output_name"])
        mask = 0.5 * (1.0 + np.tanh(0.5 * logits))
        return (mask * 255.0).round().astype(np.uint8).squeeze()
