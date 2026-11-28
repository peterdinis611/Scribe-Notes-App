#!/usr/bin/env python3
"""Rewrite docs/screenshots/*.png smaller without changing pixel size.

UI shots are flat color. A 256-color palette plus PNG optimization is enough
for README images. icon.png stays RGBA so the alpha edge is unchanged.
"""

from __future__ import annotations

import sys
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parents[1]
DIR = ROOT / "docs" / "screenshots"
COLORS = 256


def optimize(path: Path) -> tuple[int, int]:
    before = path.stat().st_size
    image = Image.open(path)
    if image.mode == "RGBA" or "transparency" in image.info:
        return before, before
    quantized = image.convert("RGB").quantize(colors=COLORS, method=Image.Quantize.FASTOCTREE)
    quantized.save(path, format="PNG", optimize=True)
    return before, path.stat().st_size


def main() -> int:
    if not DIR.is_dir():
        print(f"missing {DIR}", file=sys.stderr)
        return 1
    total_before = 0
    total_after = 0
    for path in sorted(DIR.glob("*.png")):
        before, after = optimize(path)
        total_before += before
        total_after += after
        print(f"{path.name:28} {before / 1024:7.0f} KB → {after / 1024:7.0f} KB")
    print(f"{'total':28} {total_before / 1024:7.0f} KB → {total_after / 1024:7.0f} KB")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
