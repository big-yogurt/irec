#!/usr/bin/env python3
"""Живые проверки постоянного стенда: inspect, обучение, PATCH, журнал, 100 кадров.

Адрес и ключ только из окружения. Скрипт не печатает ключ.
"""

from __future__ import annotations

import argparse
import base64
import io
import json
import os
import sys
import time
from pathlib import Path
from urllib import error, request

from PIL import Image


def call(api, key, method, path, body=None, timeout=8):
    data = None if body is None else json.dumps(body).encode()
    headers = {"x-api-key": key, "Content-Type": "application/json"}
    query = request.Request(
        api.rstrip("/") + path, data=data, headers=headers, method=method
    )
    try:
        with request.build_opener(request.ProxyHandler({})).open(query, timeout=timeout) as reply:
            raw = reply.read()
            if not raw:
                return reply.status, {}
            if "csv" in reply.headers.get("Content-Type", ""):
                return reply.status, raw.decode()
            return reply.status, json.loads(raw)
    except error.HTTPError as exc:
        payload = exc.read()
        try:
            parsed = json.loads(payload)
        except Exception:
            parsed = payload.decode("utf-8", "replace")
        return exc.code, parsed


def png_bytes():
    buf = io.BytesIO()
    Image.new("L", (64, 64), 180).save(buf, format="PNG")
    return buf.getvalue()


# ECC200 12×12 for bytes 00 41 ff. Same layout as detection/src/sources/demo.rs.
SYMBOL_BIN = [
    2730, 2753, 2176, 2577, 2102, 3799, 2710, 2071, 3638, 3725, 3490, 4095,
]


def binary_png():
    modules = 12
    cell = 10
    quiet = 40
    side = modules * cell
    size = side + quiet * 2
    image = Image.new("L", (size, size), 255)
    pix = image.load()
    msb = 1 << (modules - 1)
    for y, bits in enumerate(SYMBOL_BIN):
        for x in range(modules):
            if bits & (msb >> x):
                x0 = quiet + x * cell
                y0 = quiet + y * cell
                for dy in range(cell):
                    for dx in range(cell):
                        pix[x0 + dx, y0 + dy] = 0
    buf = io.BytesIO()
    image.save(buf, format="PNG")
    return buf.getvalue()


def inspect_payloads(body):
    values = []
    if not isinstance(body, dict):
        return values
    for mark in body.get("marks") or []:
        values.append(mark.get("code_hex") or mark.get("code"))
    for item in body.get("direct_reads") or []:
        if isinstance(item, str):
            values.append(item)
        elif isinstance(item, dict):
            values.append(item.get("code_hex") or item.get("code"))
    return [value for value in values if value]


def event_catchup(api, key):
    status, first = call(api, key, "GET", "/api/events?limit=100")
    if status != 200 or not isinstance(first, dict):
        return False, f"events {status}"
    revision = first.get("revision")
    ids = {row.get("id") for row in first.get("events") or []}
    status, second = call(api, key, "GET", f"/api/events?limit=100&after_revision={revision}")
    if status != 200 or not isinstance(second, dict):
        return False, f"catchup {status}"
    later = {row.get("id") for row in second.get("events") or []}
    overlap = ids & later
    # Одно и то же событие может повторно прийти с новой ревизией после восстановления.
    return True, f"revision={revision} overlap={len(overlap)} extra={len(later)}"


def ws_sample(host, port, key, limit=8, timeout=6):
    sock = __import__("socket").create_connection((host, port), timeout=timeout)
    nonce = base64.b64encode(os.urandom(16)).decode()
    sock.sendall(
        (
            f"GET / HTTP/1.1\r\nHost: {host}:{port}\r\nUpgrade: websocket\r\n"
            f"Connection: Upgrade\r\nSec-WebSocket-Key: {nonce}\r\n"
            f"Sec-WebSocket-Version: 13\r\nx-api-key: {key}\r\n\r\n"
        ).encode()
    )
    header = b""
    while b"\r\n\r\n" not in header:
        chunk = sock.recv(1024)
        if not chunk:
            break
        header += chunk
    if b"101" not in header.split(b"\r\n", 1)[0]:
        sock.close()
        return []
    sock.settimeout(timeout)
    found = []
    deadline = time.monotonic() + timeout
    while len(found) < limit and time.monotonic() < deadline:
        hdr = sock.recv(2)
        if len(hdr) < 2:
            break
        length = hdr[1] & 0x7F
        if length == 126:
            ext = sock.recv(2)
            length = int.from_bytes(ext, "big")
        elif length == 127:
            ext = sock.recv(8)
            length = int.from_bytes(ext, "big")
        data = b""
        while len(data) < length:
            piece = sock.recv(length - len(data))
            if not piece:
                break
            data += piece
        if hdr[0] & 0x0F == 1:
            try:
                payload = json.loads(data)
            except json.JSONDecodeError:
                continue
            event = payload.get("event") or {}
            if event.get("id") is not None:
                found.append(event)
    sock.close()
    return found


def collect_frames(api, key, camera, n, out):
    rows = []
    deadline = time.monotonic() + 90
    seen = set()
    while len(rows) < n and time.monotonic() < deadline:
        status, body = call(api, key, "GET", f"/api/cameras/{camera}/monitor")
        if status != 200 or not isinstance(body, dict):
            time.sleep(0.15)
            continue
        index = body.get("index")
        if index in seen:
            time.sleep(0.05)
            continue
        seen.add(index)
        marks = body.get("marks") or []
        recovery = body.get("recovery") or {}
        state = (marks[0].get("state") if marks else None) or recovery.get("state") or body.get("mode")
        duration = None
        timings = (recovery.get("timings") or {})
        if timings.get("total_us") is not None:
            duration = timings["total_us"] / 1000.0
        rows.append(
            {
                "state": state,
                "duration_ms": duration,
                "generation": body.get("generation"),
                "process_fps_requested": body.get("process_fps_requested"),
                "stream_fps_actual": body.get("stream_fps_actual"),
                "code": (marks[0].get("code") if marks else None) or recovery.get("code"),
            }
        )
    out.write_text("\n".join(json.dumps(row, ensure_ascii=False) for row in rows) + "\n")
    os.chmod(out, 0o600)
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--image", type=Path)
    parser.add_argument("--frames", type=int, default=100)
    parser.add_argument("--jsonl", type=Path, default=Path("/tmp/irec-live-frames.jsonl"))
    parser.add_argument("--stream", type=int, default=int(os.environ.get("IREC_STREAM") or 0))
    args = parser.parse_args()
    api = os.environ.get("IREC_API")
    key = os.environ.get("IREC_KEY")
    if not api or not key:
        print("Задайте IREC_API и IREC_KEY.", file=sys.stderr)
        return 2
    failures = []

    status, _ = call(api, "", "GET", "/health")
    print(f"health {status}")
    if status != 200:
        failures.append("health")

    status, _ = call(api, "", "GET", "/api/session")
    print(f"session without key {status}")
    if status != 401:
        failures.append("anon")

    status, session = call(api, key, "GET", "/api/session")
    print(f"session {status} role={session.get('role') if isinstance(session, dict) else session}")
    if status != 200:
        failures.append("session")

    image = args.image.read_bytes() if args.image and args.image.is_file() else png_bytes()
    status, inspect = call(
        api,
        key,
        "POST",
        "/api/inspect",
        {"image_base64": base64.b64encode(image).decode(), "recover": False},
        timeout=20,
    )
    print(f"inspect {status} persisted={inspect.get('persisted') if isinstance(inspect, dict) else inspect}")
    if status != 200 or not isinstance(inspect, dict) or inspect.get("persisted") is not False:
        failures.append("inspect")
    status, _ = call(api, key, "POST", "/api/inspect", {"path": "/etc/passwd"})
    print(f"inspect path rejected {status}")
    if status != 422:
        failures.append("inspect-path")

    status, binary = call(
        api,
        key,
        "POST",
        "/api/inspect",
        {"image_base64": base64.b64encode(binary_png()).decode(), "recover": False},
        timeout=20,
    )
    texts = inspect_payloads(binary)
    print(f"inspect binary {status} payloads={texts[:6]}")
    if status != 200 or "0041ff" not in texts:
        failures.append("inspect-binary")
    ok, note = event_catchup(api, key)
    print(f"events catch-up {note}")
    if not ok:
        failures.append("catchup")
    stream = args.stream
    if stream:
        host = api.split("://", 1)[-1].split(":")[0]
        live = ws_sample(host, stream, key)
        ids = [row.get("id") for row in live]
        print(f"wss events {len(live)} unique={len(set(ids))}")
        if not live or len(set(ids)) != len(ids):
            failures.append("wss")
    status, registered = call(
        api,
        key,
        "POST",
        "/api/models",
        {
            "checksum": "0" * 64,
            "file_path": "/tmp/irec-not-a-model.onnx",
            "input_shape": "1x1x64x64",
            "output_shape": "1x1x64x64",
        },
    )
    print(f"register broken model {status}")
    if status == 201 and isinstance(registered, dict) and registered.get("id") is not None:
        pub_status, pub = call(
            api,
            key,
            "POST",
            f"/api/models/{registered['id']}/publish",
            {"control_image": "control.png"},
        )
        print(f"publish broken {pub_status} {pub if not isinstance(pub, dict) else pub.get('error')}")
        if pub_status != 422:
            failures.append("broken-model")
    elif status not in (201, 422, 409):
        failures.append("broken-model")
    backup_status, backup = call(api, key, "POST", "/api/backups")
    print(f"backup {backup_status}")
    if backup_status not in (202, 409, 503):
        failures.append("backup")

    status, dataset = call(
        api, key, "POST", "/api/training/datasets", {"target": "detector", "label": "smoke"}
    )
    print(f"dataset {status} {dataset if not isinstance(dataset, dict) else dataset.get('id')}")
    if status != 201:
        failures.append("dataset")
    else:
        status, job = call(
            api,
            key,
            "POST",
            "/api/training/jobs",
            {
                "dataset_id": dataset["id"],
                "target": "detector",
                "mode": "scratch",
                "epochs": 1,
                "device": "cpu",
            },
        )
        print(f"job {status} {job}")
        if status != 202:
            failures.append("job")
        else:
            cancel_status, cancel = call(
                api, key, "POST", f"/api/training/jobs/{job['id']}/cancel"
            )
            print(f"cancel {cancel_status} {cancel}")
            if cancel_status not in (200, 409):
                failures.append("cancel")
            time.sleep(1.5)
            status, detail = call(api, key, "GET", f"/api/training/jobs/{job['id']}")
            print(f"job detail {status} state={detail.get('state') if isinstance(detail, dict) else detail}")

    status, cameras = call(api, key, "GET", "/api/cameras")
    rows = cameras.get("cameras") if isinstance(cameras, dict) else []
    print(f"cameras {status} n={len(rows) if isinstance(rows, list) else rows}")
    demo = next((row for row in rows if row.get("external_id") == "demo-01"), None)
    other = next((row for row in rows if row.get("external_id") == "demo-02"), None)
    if not demo or demo.get("revision") is None:
        failures.append("demo-01")
    else:
        status, patched = call(
            api,
            key,
            "PATCH",
            "/api/cameras/demo-01",
            {"expected_revision": demo["revision"], "process_fps": 2.0},
        )
        print(f"patch fps {status} {patched}")
        if status != 200 or patched.get("calibration_reset"):
            failures.append("patch")
        status, conflict = call(
            api,
            key,
            "PATCH",
            "/api/cameras/demo-01",
            {"expected_revision": demo["revision"], "process_fps": 3.0},
        )
        print(f"stale revision {status}")
        if status != 409:
            failures.append("conflict")
        status, bad = call(
            api,
            key,
            "PATCH",
            "/api/cameras/demo-01",
            {
                "expected_revision": patched.get("revision", demo["revision"] + 1),
                "address": "rtsp://127.0.0.1/live",
            },
        )
        print(f"demo address rejected {status}")
        if status != 422:
            failures.append("demo-address")

    issued_status, issued = call(
        api, key, "POST", "/api/keys", {"role": "operator", "owner_label": "smoke-operator"}
    )
    print(f"operator key {issued_status}")
    if issued_status == 201 and isinstance(issued, dict) and issued.get("key"):
        op = issued["key"]
        status, _ = call(api, op, "POST", "/api/training/datasets", {"target": "detector", "label": "no"})
        print(f"operator training {status}")
        if status != 403:
            failures.append("operator-training")
        status, _ = call(
            api,
            op,
            "PATCH",
            "/api/cameras/demo-01",
            {"expected_revision": 1, "process_fps": 4.0},
        )
        print(f"operator patch {status}")
        if status != 403:
            failures.append("operator-patch")
        keys_status, keys = call(api, key, "GET", "/api/keys")
        key_id = None
        if keys_status == 200:
            for row in keys.get("keys") or []:
                if row.get("prefix") == issued.get("prefix"):
                    key_id = row.get("id")
        if key_id is not None:
            rev_status, _ = call(api, key, "DELETE", f"/api/keys/{key_id}")
            print(f"revoke {rev_status}")
            status, _ = call(api, op, "GET", "/api/session")
            print(f"revoked session {status}")
            if status != 401:
                failures.append("revoke")

    status, export = call(api, key, "GET", "/api/events/export")
    print(f"csv export {status} bytes={len(export) if isinstance(export, str) else type(export)}")
    if status != 200 or not isinstance(export, str) or "code_hex" not in export.split("\n", 1)[0]:
        failures.append("csv")

    if other:
        status, monitor = call(api, key, "GET", "/api/cameras/demo-02/monitor")
        codes = [mark.get("code") for mark in (monitor.get("marks") or [])] if isinstance(monitor, dict) else []
        print(f"demo-02 after patch {status} codes={codes}")
        if status != 200:
            failures.append("demo-02")

    binary_event = None
    deadline = time.monotonic() + 25
    while time.monotonic() < deadline and binary_event is None:
        status, page = call(api, key, "GET", "/api/events?camera=demo-bin&limit=20")
        for row in (page.get("events") or []) if isinstance(page, dict) else []:
            if row.get("code_hex") == "0041ff" or row.get("code") == "0041ff":
                binary_event = row
                break
        if binary_event is None:
            time.sleep(0.4)
    print(
        "journal binary",
        None
        if not binary_event
        else {
            "state": binary_event.get("state"),
            "code": binary_event.get("code"),
            "code_hex": binary_event.get("code_hex"),
            "encoding": binary_event.get("code_encoding"),
            "length": binary_event.get("code_length"),
        },
    )
    if (
        not binary_event
        or binary_event.get("code_hex") != "0041ff"
        or binary_event.get("code_length") != 3
    ):
        failures.append("journal-binary")
    status, export = call(api, key, "GET", "/api/events/export")
    print(f"csv after binary {status} has_0041ff={isinstance(export, str) and '0041ff' in export}")
    if not isinstance(export, str) or "0041ff" not in export:
        failures.append("csv-binary")

    soak_until = time.monotonic() + 15
    soak_indexes = set()
    while time.monotonic() < soak_until:
        status, body = call(api, key, "GET", "/api/cameras/demo-01/monitor")
        if status == 200 and isinstance(body, dict) and body.get("index") is not None:
            soak_indexes.add(body["index"])
        time.sleep(0.2)
    print(f"soak 15s unique_frames={len(soak_indexes)}")
    if len(soak_indexes) < 5:
        failures.append("soak")

    rows = collect_frames(api, key, "demo-01", args.frames, args.jsonl)
    print(f"frames collected {len(rows)}")
    if len(rows) < args.frames:
        failures.append("frames")

    if failures:
        print("failures: " + ", ".join(failures))
        return 1
    print("live smoke ok")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
