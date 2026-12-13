import tempfile
import unittest
from pathlib import Path

import cv2
import numpy as np

from preloaded import DMPreloadedDataset


class PairTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        for folder in ("imgs", "masks"):
            (self.root / folder).mkdir()
        self.image = self.root / "imgs" / "frame.png"
        self.mask = self.root / "masks" / "frame.png"
        cv2.imwrite(str(self.image), np.full((256, 256, 3), (0, 0, 255), np.uint8))
        cv2.imwrite(str(self.mask), np.full((256, 256), 255, np.uint8))

    def test_rgb_and_binary_target(self):
        x, y = DMPreloadedDataset(self.root)[0]
        self.assertEqual(x[:, 0, 0].tolist(), [1., 0., 0.])
        self.assertEqual(y.shape, (1, 256, 256))
        self.assertEqual(y.min().item(), 1.)

    def test_missing_pair(self):
        self.mask.rename(self.mask.with_name("other.png"))
        with self.assertRaises(ValueError):
            DMPreloadedDataset(self.root)

    def test_wrong_size_or_nonbinary(self):
        for size in (128, 256):
            cv2.imwrite(str(self.mask), np.full((size, size), 127, np.uint8))
            with self.assertRaises(ValueError):
                DMPreloadedDataset(self.root)[0]
