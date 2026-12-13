"""Isolated RTSP integration test with real decoding, calibration and source loss."""

from contextlib import ExitStack
from hashlib import sha256
import json
from pathlib import Path
import secrets
import socket
import subprocess
from tempfile import TemporaryDirectory
import time
from urllib import error, request


def run(*args):
    return subprocess.check_output(args, text=True).strip()


def eventually(check, timeout=30):
    deadline = time.monotonic() + timeout
    last = None
    while time.monotonic() < deadline:
        try:
            last = check()
            if last:
                return last
        except (error.URLError, TimeoutError, ConnectionError) as exc:
            last = str(exc)
        time.sleep(0.5)
    raise RuntimeError(f"Timeout waiting for {check.__name__}, last result {last}")


def container(stack, image, port, *options):
    name = run("docker", "run", "--rm", "-d", "-p", f"127.0.0.1::{port}", *options, image)
    stack.callback(subprocess.run, ["docker", "rm", "-f", name], stdout=subprocess.DEVNULL)
    return run("docker", "port", name, str(port))


def stop(process):
    if process.poll() is None:
        process.terminate()
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()


def start(stack, *args):
    process = subprocess.Popen(args, stdout=subprocess.DEVNULL)
    stack.callback(stop, process)
    return process


def port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def main(stack, work):
    password = secrets.token_hex(24)
    db = container(stack, "postgres:17-alpine", 5432, "-e", f"POSTGRES_PASSWORD={password}")
    url = f"postgres://postgres:{password}@{db}/postgres"
    eventually(lambda: subprocess.call(["pg_isready", "-q", "-d", url]) == 0)
    key = run("./scripts/init-db.sh", url).split()[-1]
    rtsp = container(stack, "bluenviron/mediamtx:1", 8554, "-e", "MTX_RTSPTRANSPORTS=tcp")
    model = Path("runs/demo-ecc200/best.onnx").resolve(strict=True)
    config = json.loads(Path("config.example.json").read_text())
    base = config["cameras"][0]
    sources = {"mark": f"rtsp://{rtsp}/mark", "blank": f"rtsp://{rtsp}/blank"}
    config["cameras"] = [dict(base, id=name, url=path, reconnect_delay_ms=500,
                              read_timeout_ms=2000) for name, path in sources.items()]
    config["detection"].update(model_path=str(model), input_size=160, confidence_threshold=0.3,
                               bootstrap_sha256=sha256(model.read_bytes()).hexdigest(),
                               blur_threshold=0.1)
    config["database"].update(url=url, data_dir=str(work / "data"))
    config["api"]["bind"] = f"127.0.0.1:{port()}"
    config["websocket"]["port"] = port()
    config["pipeline"].update(cold_fps=3, hot_fps=4)
    profile = work / "config.json"
    profile.write_text(json.dumps(config))
    api = "http://" + config["api"]["bind"]

    def publish(name):
        source = (["-loop", "1", "-framerate", "5", "-i", str(model.parent / "control.png")]
                  if name == "mark" else ["-f", "lavfi", "-i", "color=gray:s=160x160:r=5"])
        return start(stack, "ffmpeg", "-nostdin", "-loglevel", "error", "-re", *source,
                     "-c:v", "libx264", "-tune", "zerolatency", "-preset", "ultrafast",
                     "-crf", "10", "-pix_fmt", "yuv420p", "-g", "5", "-rtsp_transport",
                     "tcp", "-f", "rtsp", sources[name])

    def calibrate(name):
        endpoint = f"{api}/api/cameras/{name}/calibration"
        headers = {"x-api-key": key, "Content-Type": "application/json"}
        data = json.dumps(dict(zone=[0, 0, 160, 160], exposure_confirmed=True,
                               position_confirmed=True)).encode()
        with request.urlopen(request.Request(endpoint, data=data, headers=headers), timeout=3) as reply:
            return reply.status == 204

    def count(name):
        where = ("state='decoded' AND code='DM-0042-000001'" if name == "mark"
                 else "state='blurred'")
        return int(run("psql", "-XAt", url, "-c",
                       "SELECT count(*) FROM vision.scan_events e JOIN vision.cameras c "
                       f"ON c.id=e.camera_id WHERE c.external_id='{name}' AND {where}"))

    def rtsp_ready():
        try:
            with socket.create_connection(tuple(rtsp.split(":")), timeout=2):
                return True
        except OSError:
            return False

    eventually(rtsp_ready)
    first = publish("mark")
    publish("blank")
    start(stack, "target/release/rdm-vision", str(profile))
    for camera in sources:
        eventually(lambda name=camera: calibrate(name))
    eventually(lambda: count("mark") >= 3 and count("blank") >= 3)
    stop(first)
    time.sleep(3)
    mark, blank = count("mark"), count("blank")
    eventually(lambda: count("blank") >= blank + 6)
    if count("mark") != mark:
        raise RuntimeError("Stopped source still creates events")
    publish("mark")
    eventually(lambda: count("mark") >= mark + 3)
    leaks = run("psql", "-XAt", url, "-c",
                "SELECT count(*) FROM vision.scan_events e JOIN vision.cameras c "
                "ON c.id=e.camera_id WHERE c.external_id='blank' AND e.code IS NOT NULL")
    if leaks != "0":
        raise RuntimeError("Unexpected code in blank stream")
    print(json.dumps(dict(decoded=count("mark"), blank=count("blank"), cross_camera_codes=0)))


if __name__ == "__main__":
    with TemporaryDirectory() as tmp, ExitStack() as cleanup:
        main(cleanup, Path(tmp))
