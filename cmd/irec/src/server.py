import asyncio
import json
import logging
import os
import re
import signal

import grpc

from . import irec_pb2
from . import irec_pb2_grpc
from .inference import InferenceError
from .journal import Call, Journal, current_call
from .triton import ProviderUnavailable
from .pipeline import Pipeline
from .validation import CorruptImage, InvalidInput


logging.basicConfig(level=logging.INFO)
logger = logging.getLogger("irec")
REQUEST_ID = re.compile(r"[A-Za-z0-9._-]{1,128}")


def load_config(path: str) -> dict:
    with open(path, "r", encoding="utf-8") as f:
        return json.load(f)


def _read(path: str) -> bytes:
    with open(path, "rb") as f:
        return f.read()


def _credentials(tls: dict, base: str) -> grpc.ServerCredentials | None:
    if not tls["enabled"]:
        return None

    def path(value: str) -> str:
        return value if os.path.isabs(value) else os.path.join(base, value)

    cert = _read(path(tls["cert_file"]))
    key = _read(path(tls["key_file"]))
    ca_file = tls.get("client_ca_file")
    if ca_file:
        return grpc.ssl_server_credentials(
            [(key, cert)],
            root_certificates=_read(path(ca_file)),
            require_client_auth=True,
        )
    return grpc.ssl_server_credentials([(key, cert)])


def create_server(limits: dict) -> grpc.aio.Server:
    max_msg = limits["max_request_bytes"] + 1024 * 1024
    return grpc.aio.server(options=[
        ("grpc.max_receive_message_length", max_msg),
        ("grpc.max_send_message_length", max_msg),
    ])


async def serve(config_path: str | None = None) -> None:
    config_path = config_path or os.environ.get("IREC_CONFIG", "config.json")
    config = load_config(config_path)
    base = os.path.dirname(os.path.abspath(config_path))
    if "MODEL_PATH" in os.environ:
        config["model"]["path"] = os.environ["MODEL_PATH"]

    policy = config.get("journal", {})
    dsn = os.getenv("IREC_DATABASE_URL")
    journal = None
    if policy.get("required") or dsn:
        directory = policy.get("directory", "diagnostics") if policy.get("diagnostics") else None
        journal = Journal(dsn, config["model"], directory)
    logger.info("Backend=%s model=%s version=%s journal=%s",
                config["model"].get("backend", "onnx"), config["model"].get("name"),
                config["model"].get("version"), journal is not None)
    server = create_server(config["limits"])
    irec_pb2_grpc.add_IrecServicer_to_server(
        IrecServicer(Pipeline(config, base), config["limits"].get("max_concurrent_requests", 4), journal), server
    )

    host = config["server"]["host"]
    port = config["server"]["port"]
    addr = f"{host}:{port}"
    creds = _credentials(config["tls"], base)
    if creds:
        server.add_secure_port(addr, creds)
    else:
        server.add_insecure_port(addr)
    logger.info("Starting server on %s (tls=%s)", addr, bool(creds))

    loop = asyncio.get_running_loop()
    for sig in (signal.SIGINT, signal.SIGTERM):
        try:
            loop.add_signal_handler(
                sig, lambda: asyncio.create_task(server.stop(5.0))
            )
        except NotImplementedError:
            pass

    await server.start()
    await server.wait_for_termination()


class IrecServicer(irec_pb2_grpc.IrecServicer):
    def __init__(self, pipeline: Pipeline, concurrency: int = 4, journal: Journal | None = None):
        self._journal = journal
        if type(concurrency) is not int or concurrency < 1:
            raise ValueError("max_concurrent_requests must be a positive integer")
        self._available = concurrency
        self._pipeline = pipeline

    async def RecoveryImage(
        self,
        request: irec_pb2.RecoveryRequest,
        context: grpc.ServicerContext,
    ) -> irec_pb2.RecoveryResponse:
        # No await between checking and reserving a slot on this server's event loop.
        if self._available == 0:
            return await context.abort(grpc.StatusCode.RESOURCE_EXHAUSTED, "Recovery is busy")
        self._available -= 1
        try:
            return await self._recover(request, context)
        finally:
            self._available += 1

    async def _recover(self, request, context) -> irec_pb2.RecoveryResponse:
        request_id = request.request_id
        if request_id and not REQUEST_ID.fullmatch(request_id):
            return await context.abort(grpc.StatusCode.INVALID_ARGUMENT, "Invalid request_id")

        call = Call(request_id, request.event_id)
        token = current_call.set(call)
        image = mime = trace = None
        status = grpc.StatusCode.OK
        detail = ""
        try:
            timeout = request.timeout_ms / 1000 if request.timeout_ms else None
            async with asyncio.timeout(timeout):
                image, mime, trace = await self._pipeline.process(
                    request.image, request.mime_type, diagnostics=request.diagnostics
                )
        except TimeoutError:
            status, detail = grpc.StatusCode.DEADLINE_EXCEEDED, "Recovery deadline exceeded"
        except CorruptImage as exc:
            status, detail = grpc.StatusCode.DATA_LOSS, str(exc)
        except InvalidInput as exc:
            status, detail = grpc.StatusCode.INVALID_ARGUMENT, str(exc)
        except ProviderUnavailable:
            status, detail = grpc.StatusCode.UNAVAILABLE, "Model unavailable"
        except InferenceError:
            status, detail = grpc.StatusCode.INTERNAL, "Recovery inference failed"
        except Exception:
            logger.exception("Recovery failed request_id=%s", request_id)
            status, detail = grpc.StatusCode.INTERNAL, "Внутренняя ошибка сервера"
        finally:
            current_call.reset(token)

        if self._journal:
            try:
                await self._journal.record(call, status.name, image, mime)
            except Exception:
                logger.error("Journal unavailable call_id=%s", call.id)
                return await context.abort(grpc.StatusCode.UNAVAILABLE, "Recovery journal unavailable")
        failed_stage = next((name for name, _, ok in call.stages if not ok), None)
        logger.info("Recovery call_id=%s request_id=%s event_id=%s status=%s failed_stage=%s",
                    call.id, request_id, request.event_id, status.name, failed_stage)
        if status != grpc.StatusCode.OK:
            return await context.abort(status, detail)
        diagnostics = irec_pb2.RecoveryDiagnostics(**trace) if request.diagnostics and trace else None
        return irec_pb2.RecoveryResponse(
            image=image, mime_type=mime, request_id=request_id, diagnostics=diagnostics
        )
