#!/usr/bin/env python3
"""Run an isolated, temporary iREC workstation on Linux."""

import argparse
from contextlib import ExitStack
import fcntl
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
DEMO2 = 'demo-02'
DEMO_BIN = 'demo-bin'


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
    stack.callback(sp.run, [*control, '-m', 'fast', '-w', 'stop'], stdout=sp.DEVNULL, check=False)
    url = f'postgresql://postgres@localhost/postgres?host={work}'
    output = sp.check_output([ROOT / 'scripts/init-db.sh', url], text=True)
    key = output.split()[-1]
    if len(key) != 64:
        raise RuntimeError('Не удалось создать временный ключ.')
    return url, key


def open_cluster(stack, work, persistent):
    data = work / 'postgres'
    if persistent and (data / 'PG_VERSION').exists():
        control = ['pg_ctl', '-D', data]
        status = sp.run([*control, 'status'], stdout=sp.DEVNULL, stderr=sp.DEVNULL)
        if status.returncode != 0:
            started = sp.run([*control, '-o', f"-k {work} -c listen_addresses=''",
                              '-l', work / 'pg.log', '-w', 'start'], stdout=sp.DEVNULL)
            if started.returncode != 0:
                text = (work / 'pg.log').read_text(errors='replace')[-800:] if (work / 'pg.log').exists() else ''
                raise RuntimeError('PostgreSQL не запустился. ' + text)
        stack.callback(sp.run, [*control, '-m', 'fast', '-w', 'stop'], stdout=sp.DEVNULL, check=False)
        url = f'postgresql://postgres@localhost/postgres?host={work}'
        sp.check_call([ROOT / 'scripts/init-db.sh', url, '--migrate-only'])
        return url, None
    if persistent and shutil.disk_usage(work).free < 512 * 1024 * 1024:
        raise RuntimeError('Недостаточно свободного места для PostgreSQL.')
    return database(stack, work)


def remember_ports(work, persistent):
    saved = work / 'ports.json'
    if persistent and saved.exists():
        values = json.loads(saved.read_text())
        chosen = (int(values['api']), int(values['stream']), int(values['rpc']))
        for port in chosen:
            with socket.socket() as sock:
                sock.settimeout(0.3)
                if sock.connect_ex(('127.0.0.1', port)) == 0:
                    raise RuntimeError(f'Порт {port} занят. Адрес постоянного стенда не изменён.')
        return chosen
    chosen = free_ports()
    if persistent:
        saved.write_text(json.dumps(dict(api=chosen[0], stream=chosen[1], rpc=chosen[2])))
        os.chmod(saved, 0o600)
    return chosen


def model_config(profile, work, replace=True):
    spec = json.loads(profile.read_text())
    model = profile.parent / spec['model']
    control = profile.parent / spec['control']
    target = work / 'model.onnx'
    if replace or not target.exists():
        shutil.copyfile(model, target)
        digest = spec['sha256']
        if sha256(target.read_bytes()).hexdigest() != digest:
            raise RuntimeError('Контрольная сумма ONNX не совпала с локальным профилем.')
    else:
        digest = sha256(target.read_bytes()).hexdigest()
    control_target = work / 'control.png'
    if replace or not control_target.exists():
        shutil.copyfile(control, control_target)
    return dict(model_path=str(target), bootstrap_sha256=digest,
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
    deadline = time.monotonic() + 40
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
    config['detection'].update(model_config(args.profile, work, replace=not args.persistent))
    print('Подготовка базы и модели…', flush=True)
    url, key = open_cluster(stack, work, args.persistent)
    api, stream, rpc = remember_ports(work, args.persistent)
    config['api']['bind'] = f'127.0.0.1:{api}'
    config['websocket'].update(port=stream, loopback_only=True)
    config['database'].update(url=url, data_dir=str(work / 'data'))
    config['pipeline'].update(cold_fps=4, hot_fps=8)
    demo = args.demo if args.persistent else not args.usb
    config['cameras'] = [dict(type='demo', id=DEMO), dict(type='demo', id=DEMO2),
                         dict(type='demo', id=DEMO_BIN)] if demo else []
    recovery = None
    if args.no_recovery:
        config['restore_service']['enabled'] = False
    else:
        recovery, config['restore_service'] = workbench_recovery.start(stack, work, rpc, stop)
    path = work / 'config.json'
    path.write_text(json.dumps(config))
    os.chmod(path, 0o600)
    env = {k: v for k, v in os.environ.items()
           if k not in ('DATABASE_URL', 'DATA_DIR', 'API_BIND', 'IREC_MONITOR_CAMERAS')
           and not k.startswith('DETECTION_RECOVERY_')}
    env['RUST_LOG'] = 'warn'
    train_python = ROOT / '.venv-train/bin/python'
    if 'IREC_TRAIN_PYTHON' not in env and train_python.is_file():
        env['IREC_TRAIN_PYTHON'] = str(train_python)
    if demo:
        env['IREC_MONITOR_CAMERAS'] = f'{DEMO},{DEMO2},{DEMO_BIN}'
    service = sp.Popen([SERVICE, path], cwd=ROOT, env=env, start_new_session=True)
    stack.callback(stop, service)
    def healthy():
        with request.urlopen(f'http://127.0.0.1:{api}/health', timeout=2) as reply:
            return reply.status == 200
    wait_until(service, healthy, 'Сервис не отвечает.')
    if args.persistent:
        secret = work / 'initial-admin.key'
        if key:
            with tempfile.NamedTemporaryFile(mode='w', dir=work, delete=False) as out:
                out.write(key + '\n')
            os.replace(out.name, secret)
            print('Первичный ключ администратора сохранён в initial-admin.key в каталоге профиля.')
        elif secret.is_file():
            key = secret.read_text().strip() or None
    if demo and key:
        # Only the built-in synthetic sources have known geometry and exposure.
        for camera in (DEMO, DEMO2, DEMO_BIN):
            endpoint = f'cameras/{camera}/calibration'
            wait_until(service, lambda endpoint=endpoint: call(api, key, endpoint).get('frame'),
                       f'Нет тестового кадра {camera}.')
            call(api, key, endpoint, dict(zone=[0, 0, 640, 480], exposure_confirmed=True,
                                         position_confirmed=True))
    if not args.persistent and args.role != 'admin':
        key = call(api, key, 'keys', dict(role=args.role, owner_label='Demo'))['key']
    if args.check:
        def decoded():
            frame = call(api, key, f'cameras/{DEMO}/monitor')
            return any(row.get('state') == 'decoded' and row.get('code') == 'IREC-01' and row.get('crop') and row.get('corners')
                       for row in frame.get('marks', []))
        wait_until(service, decoded, 'Модель не прочитала тестовый код IREC-01.')
        print('Проверено прямое чтение IREC-01 через API мониторинга.')
        def decoded_second():
            frame = call(api, key, f'cameras/{DEMO2}/monitor')
            return any(row.get('state') == 'decoded' and row.get('code') == 'IREC-02'
                       for row in frame.get('marks', []))
        wait_until(service, decoded_second, 'Вторая демо-камера не прочитала IREC-02.')
        print('Проверено прямое чтение IREC-02 на второй демо-камере.')
        def decoded_binary():
            frame = call(api, key, f'cameras/{DEMO_BIN}/monitor')
            marks = frame.get('marks') or []
            recovery = frame.get('recovery') or {}
            return any(
                (row.get('code') == '0041ff' or row.get('code_hex') == '0041ff')
                and row.get('state') in ('decoded', 'decoded_after_recovery')
                for row in marks
            ) or recovery.get('code') in ('0041ff',) or recovery.get('code_hex') == '0041ff'
        wait_until(service, decoded_binary, 'Демо-камера с бинарным кодом не прочитала 00 41 ff.')
        print('Проверено чтение бинарного кода 0041ff.')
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
    if args.server_only:
        print(f'Сервер без окна: http://127.0.0.1:{api}  поток {stream}. Остановка — сигнал TERM.', flush=True)
        while service.poll() is None:
            time.sleep(0.5)
        return
    if args.persistent:
        print(f'Адрес для окна входа: http://127.0.0.1:{api}')
        client = sp.Popen([CLIENT], start_new_session=True, cwd=ROOT)
    else:
        client = sp.Popen([CLIENT, '--local-session'], stdin=sp.PIPE, text=True,
                          start_new_session=True, cwd=ROOT)
    stack.callback(stop, client)
    if not args.persistent:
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
    parser.add_argument('--role', choices=['admin', 'engineer', 'operator'], default=None)
    parser.add_argument('--no-recovery', action='store_true', help='Run detection without the recovery service')
    parser.add_argument('--usb', action='store_true', help='Start without synthetic input for manual camera setup')
    parser.add_argument('--check', action='store_true', help='Test detection without opening a window')
    parser.add_argument('--persistent', action='store_true', help='Keep the workstation database between launches')
    parser.add_argument('--profile-dir', type=Path, help='Private directory for an isolated persistent profile')
    parser.add_argument('--server-only', action='store_true', help='Start the persistent server without the Qt window')
    parser.add_argument('--demo', action='store_true', help='Add the synthetic camera in persistent mode')
    args = parser.parse_args()
    if args.persistent and args.role is not None:
        parser.error('В постоянном режиме роль задаёт ключ, а не параметр запуска.')
    if args.role is None:
        args.role = 'admin'
    if args.server_only and not args.persistent:
        parser.error('Сервер без окна запускается только вместе с постоянным профилем.')
    if args.check and args.persistent:
        parser.error('Проверка --check использует отдельный временный стенд и не изменяет постоянный профиль.')
    if args.usb and (args.check or (not args.persistent and args.role != 'admin')):
        parser.error('Для добавления USB-камеры нужен интерактивный режим администратора.')
    if not args.profile.is_file():
        parser.error('Создайте workbench.local.json по инструкции в detection/README.md.')
    if not SERVICE.exists() or (not args.check and not args.server_only and not CLIENT.exists()):
        parser.error('Соберите сервис и клиент по инструкции в detection/README.md.')
    if not args.check and not args.server_only and not (os.getenv('DISPLAY') or os.getenv('WAYLAND_DISPLAY')):
        parser.error('Для интерфейса нужен графический сеанс. Для проверки используйте --check.')
    if args.persistent:
        root = args.profile_dir or Path(os.environ.get('XDG_DATA_HOME', Path.home() / '.local' / 'share')) / 'irec' / 'workstation'
        root.mkdir(parents=True, exist_ok=True, mode=0o700)
        os.chmod(root, 0o700)
        lock = open(root / 'lock', 'a+')
        os.chmod(root / 'lock', 0o600)
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            parser.error('Постоянный стенд уже запущен.')
        try:
            with ExitStack() as stack:
                launch(args, stack, root)
        finally:
            fcntl.flock(lock, fcntl.LOCK_UN)
            lock.close()
        return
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
