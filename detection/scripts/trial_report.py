#!/usr/bin/env python3
"""Сводка измерений: доли с интервалом Уилсона, квантили времени, версии.

Скрипт читает JSONL с полями state, duration_ms, stage_ms. Короткая синтетика
не выдаётся за промышленную приёмку: в отчёте есть sample_kind и n.
"""

from __future__ import annotations

import argparse
import json
import os
import platform
import statistics
import sys
from datetime import datetime, timezone
from pathlib import Path


def wilson(hits: int, n: int) -> dict:
    if n <= 0:
        return {"hits": hits, "n": n, "rate": None, "wilson95": None}
    z = 1.959963984540054
    p = hits / n
    center = (p + z * z / (2 * n)) / (1 + z * z / n)
    margin = z * (p * (1 - p) / n + z * z / (4 * n * n)) ** 0.5 / (1 + z * z / n)
    return {
        "hits": hits,
        "n": n,
        "rate": p,
        "wilson95": [max(0.0, center - margin), min(1.0, center + margin)],
    }


def quantiles(values: list[float]) -> dict:
    if not values:
        return {"median": None, "p95": None, "max": None, "n": 0}
    ordered = sorted(values)
    index = min(len(ordered) - 1, max(0, int(round(0.95 * (len(ordered) - 1)))))
    return {
        "median": statistics.median(ordered),
        "p95": ordered[index],
        "max": ordered[-1],
        "n": len(ordered),
    }


def load_rows(path: Path) -> list[dict]:
    rows = []
    for line in path.read_text().splitlines():
        if line.strip():
            rows.append(json.loads(line))
    return rows


def summarize(rows: list[dict], sample_kind: str) -> dict:
    n = len(rows)
    decoded = sum(1 for row in rows if row.get("state") == "decoded")
    recovered = sum(1 for row in rows if row.get("state") == "decoded_after_recovery")
    errors = sum(1 for row in rows if row.get("state") in {"error", "recovery_timeout"})
    stages: dict[str, list[float]] = {}
    durations = [
        float(row["duration_ms"])
        for row in rows
        if row.get("duration_ms") is not None
    ]
    for row in rows:
        for name, value in (row.get("stage_ms") or {}).items():
            stages.setdefault(name, []).append(float(value))
    return {
        "generated_at": datetime.now(timezone.utc).isoformat(),
        "sample_kind": sample_kind,
        "industrial_acceptance": False,
        "cpu": platform.processor() or platform.machine(),
        "python": sys.version.split()[0],
        "n": n,
        "decoded": wilson(decoded, n),
        "decoded_after_recovery": wilson(recovered, n),
        "errors": wilson(errors, n),
        "duration_ms": quantiles(durations),
        "stages_ms": {name: quantiles(values) for name, values in stages.items()},
        "note": "Интервалы Уилсона по кадрам этой выборки. При n < 100 выборка меньше установленного минимума.",
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("jsonl", type=Path)
    parser.add_argument("--kind", default="synthetic")
    parser.add_argument("--json-out", type=Path)
    args = parser.parse_args()
    report = summarize(load_rows(args.jsonl), args.kind)
    text = json.dumps(report, ensure_ascii=False, indent=2)
    print(text)
    if args.json_out:
        args.json_out.write_text(text + "\n")
        os.chmod(args.json_out, 0o600)


if __name__ == "__main__":
    main()
