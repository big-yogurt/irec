"""Read registered pairs of RGB images and binary masks for UNet++."""

from pathlib import Path

import cv2
import numpy as np
from torch.utils.data import Dataset
from torchvision.transforms.functional import to_tensor


class DMPreloadedDataset(Dataset):
    def __init__(self, path: str):
        root = Path(path)
        self.images = root / "imgs"
        self.masks = root / "masks"
        names = {p.name for p in self.images.glob("*.png")}
        if not names or names != {p.name for p in self.masks.glob("*.png")}:
            raise ValueError(f"{root}: expected matching PNG files in imgs/ and masks/")
        self.names = sorted(names)

    def __len__(self):
        return len(self.names)

    def __getitem__(self, idx):
        name = self.names[idx]
        image = cv2.imread(str(self.images / name), cv2.IMREAD_COLOR)
        mask = cv2.imread(str(self.masks / name), cv2.IMREAD_GRAYSCALE)
        if image is None or mask is None:
            raise ValueError(f"{name}: unreadable image or mask")
        if image.shape[:2] != (256, 256) or mask.shape != (256, 256):
            raise ValueError(f"{name}: both inputs must be 256 x 256")
        if not np.all((mask == 0) | (mask == 255)):
            raise ValueError(f"{name}: expected mask values 0 and 255")
        return to_tensor(cv2.cvtColor(image, cv2.COLOR_BGR2RGB)), to_tensor(mask)
