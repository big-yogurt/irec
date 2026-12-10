import os

import numpy as np
import onnxruntime as ort


class InferenceError(Exception):
    pass


class Segmenter:
    def __init__(self, config: dict, base: str):
        path = config["path"]
        if not os.path.isabs(path):
            path = os.path.join(base, path)

        options = ort.SessionOptions()
        if config.get("intra_op_threads"):
            options.intra_op_num_threads = config["intra_op_threads"]

        available = ort.get_available_providers()
        providers = [p for p in config["providers"] if p in available]
        if not providers:
            providers = ["CPUExecutionProvider"]
        try:
            self._session = self._create(path, options, providers)
        except Exception as e:
            raise InferenceError(f"Не удалось загрузить модель: {e}") from e

        self._input = config["input_name"]
        self._output = config["output_name"]

    @staticmethod
    def _create(path: str, options: ort.SessionOptions, providers: list[str]):
        try:
            return ort.InferenceSession(path, sess_options=options, providers=providers)
        except Exception:
            if providers == ["CPUExecutionProvider"]:
                raise
            return ort.InferenceSession(
                path, sess_options=options, providers=["CPUExecutionProvider"]
            )

    def segment(self, tensor: np.ndarray) -> np.ndarray:
        try:
            logits = self._session.run([self._output], {self._input: tensor})[0]
        except Exception as e:
            raise InferenceError(f"Ошибка инференса: {e}") from e
        mask = 0.5 * (1.0 + np.tanh(0.5 * logits))
        return (mask * 255.0).round().astype(np.uint8).squeeze()
