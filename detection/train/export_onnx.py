#!/usr/bin/env python3
"""Экспорт обученной YOLO26-pose модели в ONNX для detection-service.

Сервис грузит модель через ort crate (ONNX Runtime) с letterbox 256x256.
Форму входа и выхода нужно передать при регистрации модели в API
(POST /api/models).

Использование:
    python export_onnx.py --weights best.pt --imgsz 256
"""

import argparse


def main() -> None:
    parser = argparse.ArgumentParser(description="Экспорт YOLO в ONNX")
    parser.add_argument("--weights", required=True, help="Путь к best.pt")
    parser.add_argument("--imgsz", type=int, default=256)
    args = parser.parse_args()

    try:
        from ultralytics import YOLO
    except ImportError:
        raise SystemExit("ultralytics не установлен. pip install ultralytics")

    model = YOLO(args.weights)
    onnx_path = model.export(
        format="onnx", imgsz=args.imgsz, opset=17, dynamic=False, nms=False, simplify=False,
    )

    print(f"Экспортировано: {onnx_path}")
    print(f"Форма входа: 1x3x{args.imgsz}x{args.imgsz}")
    print("Зарегистрируйте в сервисе: POST /api/models")


if __name__ == "__main__":
    main()