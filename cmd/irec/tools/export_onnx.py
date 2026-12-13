"""Export the trained restoration checkpoint for the CPU or GPU service."""

import argparse
import json
from pathlib import Path

import segmentation_models_pytorch as smp
import torch
from safetensors.torch import load_model


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("checkpoint", type=Path, help="directory with config.json and model.safetensors")
    parser.add_argument("output", type=Path, help="path for the exported model.onnx")
    args = parser.parse_args()

    config = json.loads((args.checkpoint / "config.json").read_text(encoding="utf-8"))
    if config.pop("_model_class", None) != "UnetPlusPlus":
        parser.error("checkpoint must describe a trained UnetPlusPlus model")
    if config.get("in_channels") != 3 or config.get("classes") != 1 or config.get("activation") is not None:
        parser.error("the service requires three input channels and one raw logit channel")

    model = smp.UnetPlusPlus(**(config | {"encoder_weights": None})).eval()
    load_model(model, args.checkpoint / "model.safetensors", strict=True)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    torch.onnx.export(
        model,
        (torch.zeros(1, 3, 256, 256),),
        args.output,
        input_names=["input"],
        output_names=["output"],
        opset_version=17,
        dynamo=False,
    )


if __name__ == "__main__":
    main()
