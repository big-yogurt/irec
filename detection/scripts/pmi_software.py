#!/usr/bin/env python3
"""Карта ПМИ и только те программные проверки, которые реально выполняются.

Физические GigE, ручной USB на устройстве пользователя и промышленный прогон
здесь не отмечаются как пройденные. Без адреса сервера скрипт печатает карту
и завершается с кодом 0, не рисуя зелёный статус.
"""

import json
import os
from urllib import request

SCENARIOS = [
    ("PMI-01", "manual", "Вход ключом рабочего места"),
    ("PMI-02", "software", "Отказ без ключа"),
    ("PMI-03", "manual", "Роли оператора, инженера и администратора"),
    ("PMI-04", "manual", "Журнал и мониторинг живой камеры"),
    ("PMI-05", "software", "Проверка /health"),
    ("PMI-06", "physical", "GigE-камера на линии"),
    ("PMI-07", "manual", "USB на стенде оператора"),
    ("PMI-08", "software", "Прямое чтение тестового символа, workbench --check"),
    ("PMI-09", "software", "Чтение после восстановления, workbench --check"),
    ("PMI-10", "manual", "Смена адреса работающей камеры двумя клиентами"),
    ("PMI-11", "manual", "Бинарный код в журнале, HEX"),
    ("PMI-12", "manual", "Обучение из интерфейса до ONNX"),
    ("PMI-13", "manual", "Отмена задания и повтор после перезапуска"),
    ("PMI-14", "manual", "Отзыв ключа и обрыв WebSocket"),
    ("PMI-15", "manual", "Недоступность PostgreSQL и возврат"),
    ("PMI-16", "manual", "Отказ gRPC и возврат"),
    ("PMI-17", "manual", "Обрыв одной из двух камер"),
    ("PMI-18", "manual", "Конкурентная запись"),
    ("PMI-19", "manual", "Битый файл модели не публикуется"),
    ("PMI-20", "manual", "Восстановление архива в отдельную базу"),
    ("PMI-21", "manual", "Нагрузка не короче ста кадров, отдельно от синтетики"),
]


def call(url, path, key=None):
    headers = {}
    if key:
        headers["x-api-key"] = key
    query = request.Request(url.rstrip("/") + path, headers=headers)
    with request.urlopen(query, timeout=3) as reply:
        return reply.status, reply.read()


def live(url, key):
    status, _ = call(url, "/health")
    print(f"PMI-05 health {status}")
    try:
        call(url, "/api/session")
        print("PMI-02 без ключа не получил отказ")
        return 1
    except Exception as exc:
        code = getattr(exc, "code", None)
        print(f"PMI-02 без ключа отклонён: {code}")
        if code != 401:
            return 1
    if not key:
        print("Живой ключ не передан, проверка сессии пропущена.")
        return 0
    status, body = call(url, "/api/session", key)
    role = json.loads(body).get("role")
    print(f"PMI-01 сессия {status} роль {role}")
    return 0 if status == 200 and role else 1


def main():
    for code, kind, title in SCENARIOS:
        print(f"{code}\t{kind}\t{title}")
    url = os.environ.get("IREC_API")
    if not url:
        print("Живой сервер не задан. Автоматические пункты не выполнялись.")
        return
    raise SystemExit(live(url, os.environ.get("IREC_KEY", "")))


if __name__ == "__main__":
    main()
