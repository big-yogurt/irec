import asyncio
import json
import logging
import os
import signal

import grpc

from . import irec_pb2
from . import irec_pb2_grpc
from .inference import InferenceError
from .pipeline import Pipeline
from .validation import InvalidInput


logging.basicConfig(level=logging.INFO)
logger = logging.getLogger("irec")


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


async def serve(config_path: str | None = None) -> None:
    config_path = config_path or os.environ.get("IREC_CONFIG", "config.json")
    config = load_config(config_path)
    base = os.path.dirname(os.path.abspath(config_path))
    if "MODEL_PATH" in os.environ:
        config["model"]["path"] = os.environ["MODEL_PATH"]

    limit = config["limits"]["max_request_bytes"]
    max_msg = limit + 1024 * 1024
    server = grpc.aio.server(options=[
        ("grpc.max_receive_message_length", max_msg),
        ("grpc.max_send_message_length", max_msg),
    ])
    irec_pb2_grpc.add_IrecServicer_to_server(
        IrecServicer(Pipeline(config, base)), server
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
    def __init__(self, pipeline: Pipeline):
        self._pipeline = pipeline

    async def RecoveryImage(
        self,
        request: irec_pb2.RecoveryRequest,
        context: grpc.ServicerContext,
    ) -> irec_pb2.RecoveryResponse:
        try:
            image, mime = await self._pipeline.process(
                request.image, request.mime_type
            )
        except InvalidInput as e:
            return await context.abort(grpc.StatusCode.INVALID_ARGUMENT, str(e))
        except InferenceError as e:
            return await context.abort(grpc.StatusCode.UNAVAILABLE, str(e))
        except Exception:
            logger.exception("Ошибка обработки изображения")
            return await context.abort(
                grpc.StatusCode.INTERNAL, "Внутренняя ошибка сервера"
            )
        return irec_pb2.RecoveryResponse(image=image, mime_type=mime)
