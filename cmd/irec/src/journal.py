"""One independent trace per RPC. Only database metadata crosses the service boundary."""

import asyncio
from contextlib import contextmanager
from contextvars import ContextVar
from dataclasses import dataclass, field
from datetime import datetime, timezone
from hashlib import sha256
from pathlib import Path
from time import perf_counter
from uuid import uuid4


@dataclass
class Call:
    request_id: str
    event_id: int
    id: str = field(default_factory=lambda: str(uuid4()))
    started_at: datetime = field(default_factory=lambda: datetime.now(timezone.utc))
    start: float = field(default_factory=perf_counter)
    stages: list = field(default_factory=list)


current_call = ContextVar("current_call", default=None)


@contextmanager
def stage(name):
    start = perf_counter()
    succeeded = False
    try:
        yield
        succeeded = True
    finally:
        call = current_call.get()
        if call is not None:
            call.stages.append((name, (perf_counter() - start) * 1000, succeeded))


class Journal:
    def __init__(self, dsn, model, directory=None):
        self._dsn = dsn
        self._model = (model.get("backend", "onnx"), model["name"], str(model["version"]))
        self._directory = Path(directory) if directory else None

    async def record(self, call, outcome, image=None, mime=None):
        if not self._dsn:
            raise RuntimeError("Missing recovery journal DSN")
        import psycopg

        elapsed = (perf_counter() - call.start) * 1000
        async with asyncio.timeout(3):
            async with await psycopg.AsyncConnection.connect(self._dsn, connect_timeout=2) as db:
                await db.execute(
                    "INSERT INTO restoration.model_versions(backend,model_name,version) "
                    "VALUES (%s,%s,%s) ON CONFLICT DO NOTHING", self._model)
                result = await db.execute(
                    "SELECT id FROM restoration.model_versions "
                    "WHERE backend=%s AND model_name=%s AND version=%s", self._model)
                model_id, = await result.fetchone()
                await db.execute(
                    "INSERT INTO restoration.recovery_calls "
                    "(id,request_id,event_id,model_id,started_at,duration_ms,outcome) "
                    "VALUES (%s,%s,%s,%s,%s,%s,%s)",
                    (call.id, call.request_id, call.event_id, model_id,
                     call.started_at, elapsed, outcome))
                for name, duration, succeeded in call.stages:
                    await db.execute(
                        "INSERT INTO restoration.stage_runs(call_id,stage,duration_ms,succeeded) "
                        "VALUES (%s,%s,%s,%s)", (call.id, name, duration, succeeded))
                if self._directory and image:
                    suffix = {"image/png": "png", "image/jpeg": "jpg", "image/webp": "webp"}[mime]
                    filename = f"{call.id}.{suffix}"
                    await asyncio.to_thread(self._write, filename, image)
                    await db.execute(
                        "INSERT INTO restoration.artifacts(call_id,path,sha256) VALUES (%s,%s,%s)",
                        (call.id, filename, sha256(image).hexdigest()))

    def _write(self, filename, data):
        self._directory.mkdir(mode=0o700, parents=True, exist_ok=True)
        with (self._directory / filename).open("xb") as target:
            target.write(data)
