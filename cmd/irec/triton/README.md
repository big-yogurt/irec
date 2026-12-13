# Локальная проверка Triton на CPU

Профиль для Linux x86-64 запускает отдельный Triton Inference Server из
пакета NVIDIA PyTriton. Python-бэкенд Triton загружает UNet++ через ONNX
Runtime. Сервер слушает gRPC только на 127.0.0.1. HTTP и метрики выключены.
Файл `model/model.onnx` нужен на стороне сервера. Веса остаются на диске
в одном экземпляре. Все команды выполняются из `cmd/irec`.

## Окружения

```bash
work=$(mktemp -d)
uv venv --python 3.12 "$work/provider"
uv pip install --python "$work/provider/bin/python" --no-deps nvidia-pytriton==0.7.0
uv pip install --python "$work/provider/bin/python" numpy==1.26.4 onnxruntime==1.32.0
uv venv --python 3.12 "$work/recovery"
python="$work/recovery/bin/python"
uv pip install --python "$python" -r requirements.txt
"$python" -m grpc_tools.protoc -I. --python_out=. --grpc_python_out=. src/irec.proto
```

Пакет PyTriton нужен только для поставляемых с ним бинарных файлов.
Зависимости его Python API не устанавливаются. Для этого бэкенда
используется отдельная NumPy 1.26.4. С NumPy 2.5.1 на тестовом стенде
модель показывала READY, но возвращала ноль байт при корректной форме
выхода. Клиент проверяет версию, имя и содержимое ответа.

## Остановка и восстановление

```bash
"$python" -m tools.test_triton_restart "$work/provider/bin/python"
```

Тест поднимает локальный gRPC восстановления без TLS на случайном порту,
дважды запускает настоящий Triton и не перезапускает клиент. Проверяются
успех, код UNAVAILABLE при остановке провайдера и совпадение масок после
повторного запуска. Используется изолированное окружение без БД.

## Запуск с TLS и журналом

```bash
"$work/provider/bin/python" tools/triton_cpu.py --port 8001
```

В другом терминале из того же каталога запустите службу восстановления
с помощью `"$python" -m src`, указав путь к интерпретатору второго окружения.
Перед запуском подготовьте отдельную копию `config.json` и задайте её путь
в `IREC_CONFIG`. Укажите `model.backend=triton`, `model.address=127.0.0.1:8001`,
`model.name=unet`, `model.version=1`, `model.output_kind=logits`.
Поля входа и выхода остаются `input` и `output`. Сертификаты разрешаются
относительно каталога настроек. Установите `journal.required=true` и задайте
`IREC_DATABASE_URL` после [миграции](../migrations/001_restoration.sql).

Конфигурация рассчитана на вход FP32 1×3×256×256 и логиты FP32
1×1×256×256. Работают два экземпляра модели по два потока. Для проверки
необходимы настоящие запросы к модели. Статуса готовности недостаточно.

Профиль локального CPU запускается независимо от Compose. Для другого
образа Triton нужно обеспечить совместимые версии Python-бэкенда,
библиотек и модели внутри контейнера. Перенос результатов замеров на
другой стенд требует повторной проверки.
