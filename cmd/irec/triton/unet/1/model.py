"""CPU deployment of the pinned UNet++ weights inside Triton's Python backend."""

from pathlib import Path

import onnxruntime as ort
import triton_python_backend_utils as pb


class TritonPythonModel:
    def initialize(self, args):
        options = ort.SessionOptions()
        options.intra_op_num_threads = 2
        path = Path(__file__).with_name("model.onnx")
        self.session = ort.InferenceSession(str(path), options, providers=["CPUExecutionProvider"])
        source, = self.session.get_inputs()
        target, = self.session.get_outputs()
        for tensor, name, channels in ((source, "input", 3), (target, "output", 1)):
            if (tensor.name != name or tensor.type != "tensor(float)"
                    or tensor.shape != [1, channels, 256, 256]):
                raise ValueError(f"Unexpected tensor contract for {name}")

    def execute(self, requests):
        responses = []
        for request in requests:
            image = pb.get_input_tensor_by_name(request, "input").as_numpy()
            logits, = self.session.run(["output"], {"input": image})
            responses.append(pb.InferenceResponse(output_tensors=[pb.Tensor("output", logits)]))
        return responses
