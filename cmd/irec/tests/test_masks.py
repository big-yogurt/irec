import unittest

import numpy as np

from src.adaptive_grid import reconstruct
from src.inference import InferenceError, binary_mask


class MaskTests(unittest.TestCase):
    def test_bad_output(self):
        for logits in (np.zeros((1, 256, 256)), np.full((1, 1, 256, 256), np.nan)):
            with self.assertRaises(InferenceError):
                binary_mask(logits)

    def test_binary(self):
        logits = np.ones((1, 1, 256, 256), dtype=np.float32)
        logits[..., :128] = -0.01
        self.assertEqual(np.unique(binary_mask(logits)).tolist(), [0, 255])

    def test_empty_mask_is_copied(self):
        image = np.full((256, 256), 255, np.uint8)
        out = reconstruct(image)
        np.testing.assert_array_equal(out, image)
        self.assertFalse(np.shares_memory(out, image))

    def test_small_marks_are_not_expanded(self):
        image = np.full((256, 256), 255, np.uint8)
        image[10:30, 20:40] = 0
        np.testing.assert_array_equal(reconstruct(image), image)

    def test_input_is_not_modified(self):
        mask = np.random.default_rng(42).integers(0, 2, (128, 128), dtype=np.uint8) * 255
        before = mask.copy()
        reconstruct(mask)
        np.testing.assert_array_equal(mask, before)

    def test_grid_rotations(self):
        cells = np.random.default_rng(42).integers(0, 2, (14, 14), dtype=np.uint8) * 255
        cells[0, ::2] = 0
        cells[0, 1::2] = 255
        cells[::2, -1] = 255
        cells[1::2, -1] = 0
        cells[:, 0] = 0
        cells[-1] = 0
        mask = np.pad(cells.repeat(12, axis=0).repeat(12, axis=1), 44, constant_values=255)
        for turn in range(4):
            expected = np.rot90(mask, turn).copy()
            np.testing.assert_array_equal(reconstruct(expected), expected)


    def test_output_format_on_unstructured_masks(self):
        # The original grid may paint a border on these inputs. A mask alone
        # must never be treated as evidence of a successful decode.
        for level in (0, 255):
            mask = np.full((256, 256), level, np.uint8)
            for step in (0, 8):
                if step:
                    mask[::step] = 255 - level
                out = reconstruct(mask)
                self.assertEqual(out.shape, mask.shape)
                self.assertEqual(out.dtype, mask.dtype)
                self.assertTrue(np.isin(out, [0, 255]).all())
