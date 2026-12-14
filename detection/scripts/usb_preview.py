"""Local USB preview for the Rust Data Matrix detector. No capture files or network."""

import argparse
import json
from pathlib import Path
import struct
import subprocess
import time

import cv2
import numpy as np


ROOT = Path(__file__).resolve().parents[1]
TITLE = "iREC | USB | Esc to quit"


def analyze(reader, image):
    gray = cv2.cvtColor(image, cv2.COLOR_BGR2GRAY)
    h, w = gray.shape
    reader.stdin.write(struct.pack("<II", w, h))
    reader.stdin.write(gray.tobytes())
    reader.stdin.flush()
    line = reader.stdout.readline()
    if not line:
        raise SystemExit("Детектор завершился. Проверьте путь к ONNX и сообщения выше.")
    return json.loads(line)


def preview(image, results, elapsed, confidence):
    for item in results:
        corners = np.rint(item["corners"]).astype(np.int32)
        color = (90, 225, 85) if item["read"] else (0, 183, 255)
        cv2.polylines(image, [corners], True, color, 3, cv2.LINE_AA)
        x, y = corners.min(axis=0)
        label = "READ" if item["read"] else "FOUND"
        cv2.putText(image, f"{label} {item['score']:.0%}", (max(0, x), max(51, y - 8)),
                    cv2.FONT_HERSHEY_SIMPLEX, .6, color, 2, cv2.LINE_AA)
    cv2.rectangle(image, (0, 0), (image.shape[1], 29), (24, 24, 24), -1)
    status = f"Found {len(results)}   Read {sum(r['read'] for r in results)}   {elapsed:.0f} ms   min {confidence:.0%}"
    cv2.putText(image, status, (8, 21), cv2.FONT_HERSHEY_SIMPLEX, .52, (245, 245, 245), 1, cv2.LINE_AA)
    cv2.imshow(TITLE, image)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group()
    source.add_argument("--camera", type=int, help="N for /dev/videoN")
    source.add_argument("--image", type=Path, help="Check a local image instead of the camera")
    parser.add_argument("--model", type=Path, required=True, help="Local 256x256 ONNX detector")
    parser.add_argument("--confidence", type=float, default=.45)
    parser.add_argument("--headless", action="store_true", help="Single frame, print counts only")
    args = parser.parse_args()
    if not 0 <= args.confidence <= 1:
        parser.error("confidence must be between 0 and 1")
    model = args.model.resolve()
    if not model.is_file():
        parser.error(f"Модель не найдена: {model}")
    if not args.image and not list(Path("/dev").glob("video[0-9]*")):
        parser.error("Нет /dev/video*. Подключите USB-камеру и проверьте v4l2-ctl --list-devices.")
    binary = ROOT / "target/release/examples/usb_reader"
    sources = [ROOT / "examples/usb_reader.rs", ROOT / "Cargo.lock", ROOT / "Cargo.toml",
               ROOT / "build.rs", *(ROOT / "src").rglob("*.rs"), *(ROOT / "proto").glob("*.proto")]
    if not binary.exists() or any(p.stat().st_mtime > binary.stat().st_mtime for p in sources):
        subprocess.run(["cargo", "build", "--release", "--locked", "--example", "usb_reader"],
                       cwd=ROOT, check=True)
    command = [binary, model, str(args.confidence)]
    camera = None
    try:
        if args.image:
            frame = cv2.imread(str(args.image))
            if frame is None:
                parser.error("Не удалось открыть снимок.")
        else:
            indexes = [args.camera] if args.camera is not None else sorted(
                int(p.name[5:]) for p in Path("/dev").glob("video[0-9]*") if p.name[5:].isdigit())
            for index in indexes:
                camera = cv2.VideoCapture(index, cv2.CAP_V4L2)
                if camera.isOpened():
                    camera.set(cv2.CAP_PROP_BUFFERSIZE, 1)
                    if camera.read()[0]:
                        print(f"Камера /dev/video{index}. Выход — Esc или Q.")
                        break
                camera.release()
            else:
                parser.error("Нет доступной камеры. Проверьте права и закройте другие программы захвата.")
        with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE) as reader:
            while True:
                if camera is not None:
                    ok, frame = camera.read()
                    if not ok:
                        raise SystemExit("Нет кадра с камеры.")
                h, w = frame.shape[:2]
                if max(h, w) > 1024:
                    scale = 1024 / max(h, w)
                    frame = cv2.resize(frame, None, fx=scale, fy=scale, interpolation=cv2.INTER_AREA)
                start = time.monotonic()
                results = analyze(reader, frame)
                if args.headless:
                    print(f"Найдено: {len(results)}, прочитано: {sum(item['read'] for item in results)}")
                    return
                preview(frame, results, 1000 * (time.monotonic() - start), args.confidence)
                key = cv2.waitKey(1 if camera is not None else 0)
                if args.image or key in (27, ord("q")) or cv2.getWindowProperty(TITLE, cv2.WND_PROP_VISIBLE) < 1:
                    break
    finally:
        if camera is not None:
            camera.release()
        if not args.headless:
            cv2.destroyAllWindows()


if __name__ == "__main__":
    main()
