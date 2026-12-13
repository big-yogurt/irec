#!/usr/bin/env python3
"""Обрыв gRPC восстановления и PostgreSQL с возвратом на изолированном профиле.

Ищет только процессы выбранного каталога профиля. Чужие postgres не трогает.
IREC_API, IREC_KEY и IREC_PROFILE обязательны.
"""

from __future__ import annotations

import json
import os
import signal
import subprocess
import sys
import time
from pathlib import Path
from urllib import error, request


def call(api, key, path, timeout=5):
    headers = {"x-api-key": key} if key else {}
    query = request.Request(api.rstrip("/") + path, headers=headers)
    try:
        with request.build_opener(request.ProxyHandler({})).open(query, timeout=timeout) as reply:
            return reply.status, json.loads(reply.read() or b"{}")
    except error.HTTPError as exc:
        return exc.code, {}
    except Exception:
        return 0, {}


def pids_for(profile: Path, needle: str):
    found = []
    marker = str(profile).encode()
    needle_b = needle.encode()
    proc = Path("/proc")
    if not proc.is_dir():
        return found
    for entry in proc.iterdir():
        if not entry.name.isdigit():
            continue
        try:
            cmd = (entry / "cmdline").read_bytes().replace(b"\x00", b" ")
            env = (entry / "environ").read_bytes().replace(b"\x00", b" ")
        except OSError:
            continue
        if needle_b in cmd and (marker in cmd or marker in env):
            found.append(int(entry.name))
    return found


def wait_health(api, key, want_ready, timeout=20):
    deadline = time.monotonic() + timeout
    last = None
    while time.monotonic() < deadline:
        status, body = call(api, key, "/health")
        last = (status, body.get("database_ready") if isinstance(body, dict) else None)
        if status == 200 and last[1] is want_ready:
            return last
        time.sleep(0.3)
    return last


def main():
    api = os.environ.get("IREC_API")
    key = os.environ.get("IREC_KEY")
    profile = Path(os.environ.get("IREC_PROFILE", ""))
    if not api or not key or not profile.is_dir():
        print("Задайте IREC_API, IREC_KEY и IREC_PROFILE.", file=sys.stderr)
        return 2
    failures = []
    recovery = pids_for(profile, "-m src") or pids_for(profile, "src.server")
    postgres = pids_for(profile / "postgres", "postgres")
    print(f"recovery pids={recovery} postgres pids={postgres[:6]}")
    if recovery:
        os.kill(recovery[0], signal.SIGSTOP)
        time.sleep(4)
        status, monitor = call(api, key, "/api/cameras/demo-01/monitor")
        reason = monitor.get("reason") if isinstance(monitor, dict) else None
        print(f"after grpc stop monitor {status} reason={reason}")
        os.kill(recovery[0], signal.SIGCONT)
        time.sleep(3)
        status, monitor = call(api, key, "/api/cameras/demo-01/monitor")
        print(f"after grpc cont monitor {status} reason={monitor.get('reason') if isinstance(monitor, dict) else None}")
        if status != 200:
            failures.append("grpc-return")
    else:
        print("процесс восстановления не найден, пункт пропущен")
    data = profile / "postgres"
    if data.is_dir():
        subprocess.run(
            ["pg_ctl", "-D", str(data), "-m", "fast", "-w", "stop"],
            stdout=subprocess.DEVNULL,
            check=False,
        )
        ready = wait_health(api, key, False, timeout=8)
        print(f"after pg stop health={ready}")
        started = subprocess.run(
            [
                "pg_ctl",
                "-D",
                str(data),
                "-o",
                f"-k {profile} -c listen_addresses=''",
                "-l",
                str(profile / "pg.log"),
                "-w",
                "start",
            ],
            stdout=subprocess.DEVNULL,
        )
        if started.returncode != 0:
            failures.append("pg-start")
        ready = wait_health(api, key, True, timeout=15)
        print(f"after pg start health={ready}")
        status, session = call(api, key, "/api/session")
        print(f"session after pg {status}")
        if status != 200 or not (ready and ready[1] is True):
            failures.append("pg-return")
    else:
        print("postgres профиля не найден, пункт пропущен")
        failures.append("pg-missing")
    if failures:
        print("failures: " + ", ".join(failures))
        return 1
    print("fault smoke ok")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
