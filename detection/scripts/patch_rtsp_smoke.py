#!/usr/bin/env python3
"""Две виртуальные RTSP-камеры: смена адреса первой, вторая продолжает, PID тот же."""

from contextlib import ExitStack
from hashlib import sha256
import json
from pathlib import Path
import socket
import subprocess
import tempfile
import time
from urllib import error, request

ROOT = Path(__file__).resolve().parents[1]
MODEL = ROOT / "runs/demo-ecc200/best.onnx"
CONTROL = ROOT / "runs/demo-ecc200/control.png"


def run(*args):
    return subprocess.check_output(args, text=True).strip()


def port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def stop(process):
    if process.poll() is None:
        process.terminate()
        try:
            process.wait(timeout=6)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()


def call(api, key, method, path, body=None, timeout=8):
    data = None if body is None else json.dumps(body).encode()
    headers = {"x-api-key": key, "Content-Type": "application/json"}
    query = request.Request(api.rstrip("/") + path, data=data, headers=headers, method=method)
    try:
        with request.build_opener(request.ProxyHandler({})).open(query, timeout=timeout) as reply:
            raw = reply.read()
            return reply.status, json.loads(raw) if raw else {}
    except error.HTTPError as exc:
        return exc.code, json.loads(exc.read() or b"{}")


def eventually(check, timeout=40):
    deadline = time.monotonic() + timeout
    last = None
    while time.monotonic() < deadline:
        try:
            last = check()
            if last:
                return last
        except Exception as exc:
            last = str(exc)
        time.sleep(0.4)
    raise RuntimeError(f"timeout {check.__name__}: {last}")


def main():
    if not MODEL.is_file() or not CONTROL.is_file():
        raise SystemExit("нужны runs/demo-ecc200/{best.onnx,control.png}")
    with tempfile.TemporaryDirectory(prefix="irec-rtsp-") as tmp, ExitStack() as stack:
        work = Path(tmp)
        data = work / "postgres"
        subprocess.run(
            ["initdb", "-U", "postgres", "-D", data, "--auth-local=trust", "--auth-host=reject"],
            check=True, stdout=subprocess.DEVNULL,
        )
        subprocess.run(
            ["pg_ctl", "-D", data, "-o", f"-k {work} -c listen_addresses=''",
             "-l", work / "pg.log", "-w", "start"],
            check=True, stdout=subprocess.DEVNULL,
        )
        stack.callback(subprocess.run, ["pg_ctl", "-D", data, "-m", "fast", "-w", "stop"],
                       stdout=subprocess.DEVNULL, check=False)
        url = f"postgresql://postgres@localhost/postgres?host={work}"
        key = run(str(ROOT / "scripts/init-db.sh"), url).split()[-1]
        name = run("docker", "run", "--rm", "-d", "-p", "127.0.0.1::8554",
                   "-e", "MTX_RTSPTRANSPORTS=tcp", "bluenviron/mediamtx:1")
        stack.callback(subprocess.run, ["docker", "rm", "-f", name], stdout=subprocess.DEVNULL)
        mapped = run("docker", "port", name, "8554").splitlines()[0]
        mapped = mapped.replace("0.0.0.0", "127.0.0.1").replace("[::]", "127.0.0.1")
        rtsp = "rtsp://" + mapped
        mark, blank = f"{rtsp}/mark", f"{rtsp}/blank"
        host, mapped_port = mapped.rsplit(":", 1)
        eventually(lambda: socket.create_connection((host, int(mapped_port)), timeout=2).close() or True)

        def publish(path, source):
            return subprocess.Popen(
                ["ffmpeg", "-nostdin", "-loglevel", "error", "-re", *source,
                 "-c:v", "libx264", "-tune", "zerolatency", "-preset", "ultrafast",
                 "-crf", "10", "-pix_fmt", "yuv420p", "-g", "5", "-rtsp_transport", "tcp",
                 "-f", "rtsp", path],
            )

        def wait_publish(path, source):
            deadline = time.monotonic() + 20
            last = None
            while time.monotonic() < deadline:
                proc = publish(path, source)
                time.sleep(0.8)
                if proc.poll() is None:
                    stack.callback(stop, proc)
                    return proc
                last = proc.returncode
            raise RuntimeError(f"ffmpeg {path} exit {last}")

        mark_src = ["-loop", "1", "-framerate", "5", "-i", str(CONTROL)]
        blank_src = ["-f", "lavfi", "-i", "color=gray:s=160x160:r=5"]
        wait_publish(mark, mark_src)
        wait_publish(blank, blank_src)
        config = json.loads((ROOT / "config.example.json").read_text())
        config["cameras"] = []
        config["restore_service"]["enabled"] = False
        config["detection"].update(
            model_path=str(MODEL), input_size=160, confidence_threshold=0.3,
            bootstrap_sha256=sha256(MODEL.read_bytes()).hexdigest(), blur_threshold=0.1,
        )
        api_port, stream_port = port(), port()
        config["api"]["bind"] = f"127.0.0.1:{api_port}"
        config["websocket"].update(port=stream_port, loopback_only=True)
        config["database"].update(url=url, data_dir=str(work / "data"))
        config["pipeline"].update(cold_fps=3, hot_fps=4)
        profile = work / "config.json"
        profile.write_text(json.dumps(config))
        env = {**{k: v for k, v in __import__("os").environ.items()
                  if k not in ("DATABASE_URL", "IREC_MONITOR_CAMERAS")},
               "IREC_MONITOR_CAMERAS": "cam-a,cam-b", "RUST_LOG": "warn"}
        service = subprocess.Popen([str(ROOT / "target/release/rdm-vision"), str(profile)],
                                   cwd=ROOT, env=env, start_new_session=True)
        stack.callback(stop, service)
        api = f"http://127.0.0.1:{api_port}"
        pid = service.pid
        eventually(lambda: call(api, key, "GET", "/health")[0] == 200)
        for cam, address in (("cam-a", mark), ("cam-b", blank)):
            status, body = call(api, key, "POST", "/api/cameras",
                                {"external_id": cam, "kind": "rtsp", "address": address})
            if status != 201:
                raise RuntimeError(f"create {cam} {status} {body}")
        listed = eventually(lambda: (
            body if (status := call(api, key, "GET", "/api/cameras"))[0] == 200
            and (body := status[1]).get("cameras")
            and all(item.get("revision") for item in body["cameras"])
            else None
        ))
        before = {item["external_id"]: item for item in listed["cameras"]}
        patched = call(api, key, "PATCH", "/api/cameras/cam-a",
                       {"expected_revision": before["cam-a"]["revision"], "address": blank})
        print("patch", patched[0], patched[1])
        if patched[0] != 200 or not patched[1].get("calibration_reset"):
            raise SystemExit("ожидался сброс калибровки при смене адреса")
        time.sleep(1)
        if service.poll() is not None:
            raise SystemExit("сервер остановился после PATCH")
        after = {item["external_id"]: item for item in call(api, key, "GET", "/api/cameras")[1]["cameras"]}
        if after["cam-b"].get("address") != before["cam-b"].get("address"):
            raise SystemExit("вторая камера изменилась")
        if after["cam-b"].get("revision") != before["cam-b"].get("revision"):
            raise SystemExit("ревизия второй камеры изменилась")
        print(json.dumps({
            "pid": pid,
            "alive": service.poll() is None,
            "cam_a": patched[1].get("address"),
            "cam_a_revision": patched[1].get("revision"),
            "cam_b": after["cam-b"].get("address"),
            "cam_b_revision": after["cam-b"].get("revision"),
            "calibration_reset": True,
        }))


if __name__ == "__main__":
    main()
