"""Сравнение вариантов восстановления без изменения исходной сетки.

Модуль не подключён к рабочему запросу. Его вызывает только явная команда.
Базовый reconstruct остаётся одним из вариантов и не подменяется.
"""

import argparse
from pathlib import Path

import cv2
import numpy as np

from . import adaptive_grid


def cells_before_border(gray: np.ndarray):
    """Те же шаги, что у reconstruct, до правки рамки. Сетку не изменяет."""
    _, bw = cv2.threshold(gray, adaptive_grid.BIN_LEVEL, 255, cv2.THRESH_BINARY)
    box = adaptive_grid._find_code_box(bw)
    if box is None:
        return None
    y0, y1, x0, x1 = box
    crop = bw[y0:y1, x0:x1]
    height, width = crop.shape
    if height < adaptive_grid.MIN_CELLS * adaptive_grid.MIN_CELL_PX or width < adaptive_grid.MIN_CELLS * adaptive_grid.MIN_CELL_PX:
        return None
    cell_px = adaptive_grid._cell_size(crop)
    if cell_px is None:
        return None
    edge = max(1, cell_px // 2)
    cols = adaptive_grid._count_cells(cell_px, width, (crop[edge], crop[height - 1 - edge]))
    rows = adaptive_grid._count_cells(cell_px, height, (crop[:, edge], crop[:, width - 1 - edge]))
    means = adaptive_grid._read_means(gray, box, rows, cols)
    return adaptive_grid._fill_cells(means)


def border_fractions(grid: np.ndarray) -> dict:
    black = grid < adaptive_grid.BIN_LEVEL
    rows, cols = black.shape
    return {
        "rows": int(rows),
        "cols": int(cols),
        "left": float(black[:, 0].mean()) if cols else 0.0,
        "right": float(black[:, -1].mean()) if cols else 0.0,
        "top": float(black[0, :].mean()) if rows else 0.0,
        "bottom": float(black[-1, :].mean()) if rows else 0.0,
    }


def l_corner(gray: np.ndarray) -> str:
    """Оценивает, у какого угла входного кадра темнее обе прилегающие стороны."""
    height, width = gray.shape[:2]
    band = max(2, min(height, width) // 12)
    edges = {
        "left": float(gray[:, :band].mean()),
        "right": float(gray[:, -band:].mean()),
        "top": float(gray[:band, :].mean()),
        "bottom": float(gray[-band:, :].mean()),
    }
    vertical = "left" if edges["left"] < edges["right"] else "right"
    horizontal = "top" if edges["top"] < edges["bottom"] else "bottom"
    return f"{vertical}-{horizontal}"


def _pad(gray: np.ndarray, border: int) -> np.ndarray:
    return cv2.copyMakeBorder(gray, border, border, border, border, cv2.BORDER_CONSTANT, value=255)


def variants(gray: np.ndarray, limit: int = 4):
    """Повороты, контраст и поле. Выход целиком не зеркалится."""
    prepared = gray if gray.ndim == 2 else cv2.cvtColor(gray, cv2.COLOR_BGR2GRAY)
    clahe = cv2.createCLAHE(clipLimit=2.0, tileGridSize=(8, 8)).apply(prepared)
    extras = [
        ("clahe", clahe),
        ("invert", cv2.bitwise_not(prepared)),
        ("clahe-invert", cv2.bitwise_not(clahe)),
        ("pad8", _pad(prepared, 8)),
        ("pad16", _pad(prepared, 16)),
        ("pad32", _pad(prepared, 32)),
        ("contrast", cv2.convertScaleAbs(prepared, alpha=1.4, beta=0)),
        ("gamma", np.clip((prepared.astype(np.float32) / 255.0) ** 0.6 * 255.0, 0, 255).astype(np.uint8)),
        ("close", cv2.morphologyEx(prepared, cv2.MORPH_CLOSE, np.ones((3, 3), np.uint8))),
        ("scale85", cv2.resize(prepared, None, fx=0.85, fy=0.85, interpolation=cv2.INTER_AREA)),
    ]
    yield "baseline", prepared
    for turns, name in ((1, "rotate90"), (2, "rotate180"), (3, "rotate270")):
        if turns >= limit:
            break
        yield name, np.ascontiguousarray(np.rot90(prepared, turns))
    for name, sample in extras:
        yield name, sample
        yield f"{name}-rot90", np.ascontiguousarray(np.rot90(sample, 1))


def compare(path: Path, limit: int = 4) -> list[dict]:
    image = cv2.imread(str(path), cv2.IMREAD_GRAYSCALE)
    if image is None:
        raise RuntimeError(f"не открывается: {path}")
    rows = []
    for name, sample in variants(image, limit):
        cells = cells_before_border(sample)
        measured = border_fractions(cells) if cells is not None else {"rows": 0, "cols": 0, "left": 0.0, "right": 0.0, "top": 0.0, "bottom": 0.0}
        rows.append({"name": name, "l_corner": l_corner(sample), **measured})
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("image", type=Path)
    parser.add_argument("--enable", action="store_true", help="Без флага сравнение не выполняется")
    args = parser.parse_args()
    if not args.enable:
        raise SystemExit("Сравнение выключено. Повторите с --enable. Рабочий запрос восстановления не изменён.")
    rows = compare(args.image)
    for row in rows:
        print(
            f"{row['name']}: {row['rows']}x{row['cols']} L={row['l_corner']} "
            f"лево {row['left']:.1%} право {row['right']:.1%} верх {row['top']:.1%} низ {row['bottom']:.1%}"
        )
    historic = next(
        (
            row
            for row in rows
            if row["rows"] == 24
            and row["cols"] == 28
            and abs(row["left"] - 0.083) < 0.02
            and abs(row["right"] - 0.167) < 0.02
            and abs(row["top"] - 0.964) < 0.02
            and abs(row["bottom"] - 0.321) < 0.02
        ),
        None,
    )
    if historic:
        print(f"совпало с историческими 24x28: {historic['name']}")
    else:
        print("исторические 24x28 и доли рамки не воспроизведены")


if __name__ == "__main__":
    main()
