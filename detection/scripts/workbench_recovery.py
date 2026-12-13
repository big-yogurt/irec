"""Start the existing recovery service as a separate loopback-only process."""

import json
import os
from pathlib import Path
import socket
import ssl
import subprocess as sp
import time


ROOT = Path(__file__).resolve().parents[2] / 'cmd' / 'irec'
PYTHON = ROOT / '.venv-workbench/bin/python'
MODEL = ROOT / 'model/model.onnx'


def wait_for_tls(process, port, ca):
    context = ssl.create_default_context(cafile=str(ca))
    context.set_alpn_protocols(['h2'])
    deadline = time.monotonic() + 30
    while time.monotonic() < deadline:
        if process.poll() is not None:
            raise RuntimeError('Сервис восстановления остановился при запуске.')
        try:
            with socket.create_connection(('127.0.0.1', port), timeout=2) as raw:
                with context.wrap_socket(raw, server_hostname='127.0.0.1') as channel:
                    if channel.selected_alpn_protocol() == 'h2':
                        return
        except (ConnectionRefusedError, TimeoutError):
            time.sleep(0.15)
    raise RuntimeError('Сервис восстановления не открыл gRPC-порт.')


def start(stack, work, port, stop):
    if not PYTHON.exists() or not MODEL.is_file() or not (ROOT / 'src/irec_pb2_grpc.py').is_file():
        raise RuntimeError('Подготовьте cmd/irec по инструкции в detection/README.md '
                           'или используйте --no-recovery для детекции без восстановления.')
    print('Запуск восстановления UNet++ по gRPC с TLS…', flush=True)
    env = {k: v for k, v in os.environ.items()
           if k not in ('IREC_DATABASE_URL', 'DATABASE_URL', 'MODEL_PATH', 'PYTHONPATH', 'PYTHONHOME')}
    certs = work / 'certs'
    sp.run(['sh', ROOT / 'gen_certs.sh'], env=dict(env, IREC_CERT_DIR=str(certs)),
           check=True, stdout=sp.DEVNULL, stderr=sp.DEVNULL)
    config = json.loads((ROOT / 'config.json').read_text())
    config['server'].update(host='127.0.0.1', port=port)
    config['tls'] = dict(enabled=True, cert_file='certs/server.crt',
                         key_file='certs/server.key', client_ca_file='')
    config['model'].update(backend='onnx', path=str(MODEL), preprocessing='clahe',
                           providers=['CPUExecutionProvider'], intra_op_threads=2)
    config['journal'] = dict(required=False, diagnostics=False)
    profile = work / 'recovery.json'
    profile.write_text(json.dumps(config))
    env.update(IREC_CONFIG=str(profile), PYTHONDONTWRITEBYTECODE='1')
    process = sp.Popen([PYTHON, '-m', 'src'], env=env, cwd=ROOT, start_new_session=True,
                       stderr=stack.enter_context((work / 'recovery.log').open('w')))
    stack.callback(stop, process)
    ca = certs / 'ca.crt'
    wait_for_tls(process, port, ca)
    settings = dict(enabled=True, endpoint=f'https://127.0.0.1:{port}',
                    timeout_ms=3000, tls=dict(ca_file=str(ca)))
    return process, settings
