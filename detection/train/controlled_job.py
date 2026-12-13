#!/usr/bin/env python3
"""Запуск доверенного обучения по файлу задания, который записал сервер."""

import argparse
import json
from pathlib import Path
import sys


def emit(payload):
    print("IREC_PROGRESS " + json.dumps(payload, ensure_ascii=False), flush=True)


def confined(root: Path, path: Path) -> Path:
    root = root.resolve()
    path = path.resolve()
    if not path.is_relative_to(root):
        raise SystemExit("путь задания выходит за корень обучения")
    return path


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path, required=True)
    parser.add_argument("--job", type=Path, required=True)
    args = parser.parse_args()
    root = args.root.resolve()
    spec = json.loads(confined(root, args.job).read_text())
    dataset = confined(root, Path(spec["dataset"]))
    out = confined(root, Path(spec["out"]))
    target = spec["target"]
    epochs = int(spec["epochs"])
    params = spec.get("params") or {}
    if target not in ("detector", "recovery") or spec["mode"] not in ("scratch", "finetune"):
        emit({"stage": "training", "error": "недопустимое задание"})
        return 2
    emit({"stage": "training", "epoch": 0, "epochs": epochs, "target": target})
    try:
        if target == "detector":
            train_detector(root, dataset, out, epochs, params, spec["mode"])
        else:
            train_recovery(root, dataset, out, epochs, params, spec["mode"])
    except Exception as exc:
        emit({"stage": "training", "error": str(exc)[:400]})
        return 2
    if not (out / "model.onnx").is_file():
        emit({"stage": "exporting", "error": "ONNX не создан"})
        return 2
    emit({"stage": "inference", "epoch": epochs, "epochs": epochs})
    return 0


def inside(root: Path, value) -> Path:
    path = Path(str(value))
    return confined(root, path if path.is_absolute() else root / path)


def train_detector(root, dataset, out, epochs, params, mode):
    from ultralytics import YOLO
    weights = params.get("weights")
    if mode == "finetune" and weights:
        weights = str(inside(root, weights))
    elif mode == "scratch" or not weights:
        weights = "yolo26n-pose.yaml"
    emit({"stage": "training", "epoch": 1, "epochs": epochs, "weights": Path(str(weights)).name})
    model = YOLO(weights, task="pose")
    model.train(
        data=str(dataset / "dataset.yaml"),
        epochs=epochs,
        imgsz=int(params.get("imgsz") or 64),
        batch=int(params.get("batch") or 2),
        device=params.get("device") or "cpu",
        workers=0,
        project=str(out),
        name="run",
        exist_ok=True,
        seed=int(params.get("seed") or 1),
        mosaic=0,
        verbose=False,
    )
    emit({"stage": "exporting", "epoch": epochs, "epochs": epochs})
    best = out / "run" / "weights" / "best.pt"
    if not best.is_file():
        raise RuntimeError("контрольная точка best.pt не появилась")
    YOLO(str(best), task="pose").export(format="onnx", imgsz=int(params.get("imgsz") or 64), opset=17)
    produced = best.with_suffix(".onnx")
    if not produced.is_file():
        raise RuntimeError("экспорт ONNX не создал файл")
    (out / "model.onnx").write_bytes(produced.read_bytes())


def train_recovery(root, dataset, out, epochs, params, mode):
    import subprocess
    train_root = Path(__file__).resolve().parents[2] / "cmd" / "train"
    save = out / "nn"
    command = [
        sys.executable, str(train_root / "__main__.py"),
        "--save_nn", str(save), "--encoder", "resnet18", "--loss", "hard_loss",
    ]
    if mode == "finetune" and params.get("weights"):
        weights = inside(root, params["weights"])
        if not weights.is_dir():
            raise RuntimeError("для дообучения нужен каталог checkpoint")
        nested = sorted(path for path in weights.iterdir() if path.is_dir())
        if nested:
            weights = nested[-1]
        command.extend(["--load_nn", str(weights)])
    command.extend([
        "train", "--epoch", str(epochs), "--batch", "1", "--num_workers", "0",
        "--train_ds_path", str(dataset / "train"),
        "--val_ds_path", str(dataset / "val"),
    ])
    if mode != "finetune":
        command.append("--from-scratch")
    emit({"stage": "training", "epoch": 1, "epochs": epochs})
    completed = subprocess.run(command, check=False, text=True, capture_output=True)
    if completed.stdout:
        print(completed.stdout, end="")
    if completed.returncode != 0:
        tail = (completed.stderr or completed.stdout or "обучение восстановления завершилось с ошибкой")[-400:]
        raise RuntimeError(tail)
    checkpoints = sorted(path for path in save.glob("*") if path.is_dir())
    if not checkpoints:
        raise RuntimeError("checkpoint восстановления не создан")
    emit({"stage": "exporting", "epoch": epochs, "epochs": epochs})
    export = Path(__file__).resolve().parents[2] / "cmd" / "irec" / "tools" / "export_onnx.py"
    exported = subprocess.run(
        [sys.executable, str(export), str(checkpoints[-1]), str(out / "model.onnx")],
        check=False, text=True, capture_output=True,
    )
    if exported.returncode != 0 or not (out / "model.onnx").is_file():
        raise RuntimeError((exported.stderr or "экспорт ONNX не выполнен")[-400:])


if __name__ == "__main__":
    sys.exit(main())
