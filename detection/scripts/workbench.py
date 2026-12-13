#!/usr/bin/env python3
"""Run an isolated, temporary iREC workstation on Linux."""

import argparse
from contextlib import ExitStack
from hashlib import sha256
import json
import os
from pathlib import Path
import shutil
import signal
import socket
import subprocess as sp
import sys
import tempfile
import time
from urllib import error, request

import workbench_recovery

ROOT = Path(__file__).resolve().parents[1]
SERVICE = ROOT / 'target/release/rdm-vision'
CLIENT = ROOT / 'client/build/detection-client'
DEMO = 'demo-01'


def free_ports():
    with socket.socket() as api, socket.socket() as stream, socket.socket() as recovery:
        for sock in (api, stream, recovery):
            sock.bind(('127.0.0.1', 0))
        return api.getsockname()[1], stream.getsockname()[1], recovery.getsockname()[1]


def database(stack, work):
    data = work / 'postgres'
    sp.run(['initdb', '-U', 'postgres', '-D', data, '--auth-local=trust', '--auth-host=reject'],
           stdout=sp.DEVNULL, check=True)
    control = ['pg_ctl', '-D', data]
    sp.run([*control, '-o', f"-k {work} -c listen_addresses=''", '-l', work / 'pg.log',
            '-w', 'start'], stdout=sp.DEVNULL, check=True)
    stack.callback(sp.run, [*control, '-m', 'fast', '-w', 'stop'], stdout=sp.DEVNULL, check=True)
    url = f'postgresql://postgres@localhost/postgres?host={work}'
    output = sp.check_output([ROOT / 'scripts/init-db.sh', url], text=True)
    key = output.split()[-1]
    if len(key) != 64:
        raise RuntimeError('Не удалось создать временный ключ.')
    return url, key


def model_config(profile, work):
    spec = json.loads(profile.read_text())
    model = profile.parent / spec['model']
    control = profile.parent / spec['control']
    target = work / 'model.onnx'
    shutil.copyfile(model, target)
    if sha256(target.read_bytes()).hexdigest() != spec['sha256']:
        raise RuntimeError('Контрольная сумма ONNX не совпала с локальным профилем.')
    shutil.copyfile(control, work / 'control.png')
    return dict(model_path=str(target), bootstrap_sha256=spec['sha256'],
                input_size=spec['size'], control_image='control.png',
                confidence_threshold=0.45, rotate_input=True, refine_edges=True,
                blur_threshold=1.0)


def stop(process):
    if process.poll() is not None:
        return
    os.killpg(process.pid, signal.SIGTERM)
    try:
        process.wait(timeout=5)
    except sp.TimeoutExpired:
        os.killpg(process.pid, signal.SIGKILL)
        process.wait()


def call(api, key, path, body=None):
    data = json.dumps(body).encode() if body is not None else None
    headers = {'x-api-key': key, 'Content-Type': 'application/json'}
    query = request.Request(f'http://127.0.0.1:{api}/api/{path}', data, headers)
    with request.build_opener(request.ProxyHandler({})).open(query, timeout=3) as reply:
        return json.loads(reply.read() or b'{}')


def wait_until(process, check, message):
    deadline = time.monotonic() + 25
    while time.monotonic() < deadline:
        if process.poll() is not None:
            raise RuntimeError('Сервис остановился при запуске. Проверьте конфигурацию и модель.')
        try:
            if check():
                return
        except error.HTTPError as exc:
            if exc.code not in (404, 422, 503):
                raise
        except (error.URLError, TimeoutError, ConnectionError):
            pass
        time.sleep(0.2)
    raise RuntimeError(message)


def launch(args, stack, work):
    config = json.loads((ROOT / 'config.example.json').read_text())
    config['detection'].update(model_config(args.profile, work))
    print('Подготовка временной базы и модели…', flush=True)
    url, key = database(stack, work)
    api, stream, rpc = free_ports()
    config['api']['bind'] = f'127.0.0.1:{api}'
    config['websocket'].update(port=stream, loopback_only=True)
    config['database'].update(url=url, data_dir=str(work / 'data'))
    config['pipeline'].update(cold_fps=4, hot_fps=8)
    config['cameras'] = [] if args.usb else [dict(type='demo', id=DEMO)]
    recovery = None
    if args.no_recovery:
        config['restore_service']['enabled'] = False
    else:
        recovery, config['restore_service'] = workbench_recovery.start(stack, work, rpc, stop)
    path = work / 'config.json'
    path.write_text(json.dumps(config))
    env = {k: v for k, v in os.environ.items()
           if k not in ('DATABASE_URL', 'DATA_DIR', 'API_BIND', 'IREC_MONITOR_CAMERAS')
           and not k.startswith('DETECTION_RECOVERY_')}
    env['RUST_LOG'] = 'warn'
    if not args.usb:
        env['IREC_MONITOR_CAMERAS'] = DEMO
    service = sp.Popen([SERVICE, path], cwd=ROOT, env=env, start_new_session=True)
    stack.callback(stop, service)
    wait_until(service, lambda: call(api, key, 'session'), 'Сервис не отвечает.')
    if not args.usb:
        # Only the built-in synthetic source has known geometry and exposure.
        endpoint = f'cameras/{DEMO}/calibration'
        wait_until(service, lambda: call(api, key, endpoint).get('frame'),
                   'Нет тестового кадра.')
        call(api, key, endpoint, dict(zone=[0, 0, 640, 480], exposure_confirmed=True,
                                     position_confirmed=True))
    if args.role != 'admin':
        key = call(api, key, 'keys', dict(role=args.role, owner_label='Demo'))['key']
    if args.check:
        def decoded():
            frame = call(api, key, f'cameras/{DEMO}/monitor')
            return any(row.get('state') == 'decoded' and row.get('code') == 'IREC-01' and row.get('crop') and row.get('corners')
                       for row in frame.get('marks', []))
        wait_until(service, decoded, 'Модель не прочитала тестовый код IREC-01.')
        print('Проверено прямое чтение IREC-01 через API мониторинга.')
        if recovery is not None:
            def recovered():
                frame = call(api, key, f'cameras/{DEMO}/monitor')
                result = frame.get('recovery') or {}
                return (result.get('state') == 'decoded_after_recovery'
                        and result.get('code') == 'IREC-01' and result.get('crop')
                        and result.get('restored') and result['timings'].get('rpc_us'))
            wait_until(recovery, recovered, 'Прямое чтение прошло, но точечный код не восстановлен.')
            print('Проверено чтение IREC-01 после восстановления через gRPC.')
        return
    print('Запуск iREC. Закройте окно, чтобы остановить стенд.', flush=True)
    client = sp.Popen([CLIENT, '--local-session'], stdin=sp.PIPE, text=True,
                      start_new_session=True, cwd=ROOT)
    stack.callback(stop, client)
    with client.stdin:
        client.stdin.write(json.dumps(dict(api=api, stream=stream, key=key, recovery=recovery is not None)) + '\n')
    while client.poll() is None:
        if recovery is not None and recovery.poll() is not None:
            print('Сервис восстановления остановился. Детекция продолжает работать.', file=sys.stderr)
            recovery = None
        if service.poll() is not None:
            raise RuntimeError('Сервис детекции завершил работу.')
        time.sleep(0.25)
    if client.returncode:
        raise RuntimeError('Клиент завершил работу с ошибкой.')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--profile', type=Path, default=ROOT / 'workbench.local.json')
    parser.add_argument('--role', choices=['admin', 'engineer', 'operator'], default='admin')
    parser.add_argument('--no-recovery', action='store_true', help='Run detection without the recovery service')
    parser.add_argument('--usb', action='store_true', help='Start without synthetic input for manual camera setup')
    parser.add_argument('--check', action='store_true', help='Test detection without opening a window')
    args = parser.parse_args()
    if args.usb and (args.check or args.role != 'admin'):
        parser.error('Для добавления USB-камеры нужен интерактивный режим администратора.')
    if not args.profile.is_file():
        parser.error('Создайте workbench.local.json по инструкции в detection/README.md.')
    if not SERVICE.exists() or (not args.check and not CLIENT.exists()):
        parser.error('Соберите сервис и клиент по инструкции в detection/README.md.')
    if not args.check and not (os.getenv('DISPLAY') or os.getenv('WAYLAND_DISPLAY')):
        parser.error('Для интерфейса нужен графический сеанс. Для проверки используйте --check.')
    with tempfile.TemporaryDirectory(prefix='irec-', dir='/tmp') as tmp, ExitStack() as stack:
        launch(args, stack, Path(tmp))


if __name__ == '__main__':
    def terminate(*_):
        raise KeyboardInterrupt
    signal.signal(signal.SIGTERM, terminate)
    try:
        main()
    except KeyboardInterrupt:
        sys.exit(130)
    except (OSError, ValueError, KeyError, RuntimeError, sp.CalledProcessError) as exc:
        sys.exit(f'Ошибка запуска стенда. {exc}')
