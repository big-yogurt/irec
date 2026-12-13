"""Version-pinned Triton gRPC inference on the isolated model network."""

import numpy as np

from .inference import InferenceError, binary_mask


class ProviderUnavailable(Exception):
    pass


class TritonSegmenter:
    def __init__(self, config):
        import tritonclient.grpc as client

        self._client = client.InferenceServerClient(url=config["address"])
        self._name = config["name"]
        self._version = str(config["version"])
        self._input = config["input_name"]
        self._output = config["output_name"]
        self._timeout = config.get("timeout_ms", 2000) / 1000
        self._logits = config.get("output_kind", "binary") == "logits"
        if not self._version.isdecimal() or not self._name or self._timeout <= 0:
            raise ValueError("Invalid Triton model configuration")

    def segment(self, tensor):
        import tritonclient.grpc as client
        from tritonclient.utils import InferenceServerException

        try:
            if not self._client.is_model_ready(self._name, self._version, client_timeout=self._timeout):
                raise ProviderUnavailable()
            source = client.InferInput(self._input, list(tensor.shape), "FP32")
            source.set_data_from_numpy(tensor)
            reply = self._client.infer(
                self._name, [source], model_version=self._version,
                outputs=[client.InferRequestedOutput(self._output)], client_timeout=self._timeout)
            response = reply.get_response()
            if response.model_name != self._name or response.model_version != self._version:
                raise InferenceError("Unexpected Triton model or version")
            if (len(response.outputs) != 1 or response.outputs[0].name != self._output
                    or len(response.raw_output_contents) != 1 or not response.raw_output_contents[0]):
                raise InferenceError("Missing Triton output data")
            try:
                output = reply.as_numpy(self._output)
            except (TypeError, ValueError, IndexError) as exc:
                raise InferenceError("Malformed Triton output tensor") from exc
        except InferenceServerException as exc:
            if exc.status() in ("StatusCode.UNAVAILABLE", "StatusCode.DEADLINE_EXCEEDED"):
                raise ProviderUnavailable() from exc
            raise InferenceError("Triton inference failed") from exc
        if self._logits:
            return binary_mask(output)
        if (output is None or output.shape not in ((1, 1, 256, 256), (1, 256, 256), (256, 256))
                or not np.isin(output, [0, 1]).all()):
            raise InferenceError("Invalid binary segmentation output")
        return output.reshape(256, 256).astype(np.uint8) * 255
