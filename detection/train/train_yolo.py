#!/usr/bin/env python3
"""Train a single-class YOLO26 pose model for the four Data Matrix corners."""

import argparse
from pathlib import Path


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--data", type=Path, required=True, help="YOLO dataset YAML")
    parser.add_argument("--epochs", type=int, default=100)
    parser.add_argument("--imgsz", type=int, default=256)
    parser.add_argument("--weights", default="yolo26n-pose.pt",
                        help="Initial weights or model YAML for training from scratch")
    parser.add_argument("--project", type=Path, default=Path("runs/dm-detect"))
    parser.add_argument("--name", default="train")
    parser.add_argument("--device", default=None)
    parser.add_argument("--batch", type=int, default=16)
    parser.add_argument("--workers", type=int, default=2)
    parser.add_argument("--seed", type=int, default=42)
    parser.add_argument("--mosaic", type=float, default=1.0,
                        help="Mosaic probability, lower it for a single large marking per photo")
    args = parser.parse_args()
    if not 0 <= args.mosaic <= 1:
        parser.error("--mosaic must be between zero and one")

    from ultralytics import YOLO

    model = YOLO(args.weights, task="pose")
    model.train(
        data=str(args.data.resolve(strict=True)),
        epochs=args.epochs,
        imgsz=args.imgsz,
        project=str(args.project.resolve()),
        name=args.name,
        device=args.device,
        batch=args.batch,
        workers=args.workers,
        seed=args.seed,
        mosaic=args.mosaic,
        fliplr=0.0,
        flipud=0.0,
        plots=False,
    )
    print(f"Best checkpoint: {model.trainer.best}")


if __name__ == "__main__":
    main()
