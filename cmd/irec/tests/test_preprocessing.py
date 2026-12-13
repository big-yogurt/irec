import unittest
from unittest.mock import patch

import cv2
import numpy as np

from src.pipeline import Pipeline


class PreprocessingTest(unittest.IsolatedAsyncioTestCase):
    async def test_rgb_mode_reaches_onnx_in_chw_order(self):
        config = {
            "limits": {"max_request_bytes": 2048, "max_image_pixels": 1024},
            "model": {"backend": "onnx", "preprocessing": "rgb"},
        }
        with patch("src.pipeline.Segmenter") as segmenter:
            segmenter.return_value.segment.return_value = np.full((256, 256), 255, np.uint8)
            pipeline = Pipeline(config, ".")
            image = np.full((10, 20, 3), [0, 0, 255], np.uint8)
            await pipeline.process(cv2.imencode(".png", image)[1].tobytes(), "image/png")
            tensor, = segmenter.return_value.segment.call_args.args
            self.assertEqual(tensor.shape, (1, 3, 256, 256))
            self.assertEqual(tensor.dtype, np.float32)
            np.testing.assert_array_equal(tensor[0, :, 0, 0], [1, 0, 0])

    def test_unknown_preprocessing_is_rejected(self):
        with self.assertRaisesRegex(ValueError, "preprocessing"):
            Pipeline({"limits": {}, "model": {"preprocessing": "auto"}}, ".")
