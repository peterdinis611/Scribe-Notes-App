#!/usr/bin/env python3
"""CI ratchet: empty catch blocks in src/ must not grow.

A catch whose body is only whitespace or comments hides IPC, parse, and
clipboard failures. noteCaught (or a real handler) is the replacement.
Lower the baseline when you remove one; do not raise it.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SRC = ROOT / "src"
BASELINE_PATH = ROOT / "scripts" / "empty-catch-baseline.txt"

CATCH_RE = re.compile(r"\bcatch\b")
SAME_LINE_RE = re.compile(r"catch(?:\s*\([^)]*\))?\s*\{([^{}]*)\}")


def _comment_only(body: str) -> bool:
    for line in body.splitlines():
        stripped = line.strip()
        if not stripped:
            continue
        if stripped.startswith("//") or stripped.startswith("/*") or stripped.startswith("*"):
            continue
        return False
    return True


def count_empty_catches(text: str) -> int:
    count = 0
    lines = text.splitlines()
    i = 0
    while i < len(lines):
        line = lines[i]
        if not CATCH_RE.search(line):
            i += 1
            continue
        same = SAME_LINE_RE.search(line)
        if same and "}" in line[line.find("catch") :]:
            if _comment_only(same.group(1)):
                count += 1
            i += 1
            continue
        if "{" not in line:
            i += 1
            continue
        body: list[str] = []
        i += 1
        while i < len(lines) and lines[i].strip() != "}":
            body.append(lines[i])
            if "{" in lines[i]:
                body = ["__nested__"]
                break
            i += 1
        if body != ["__nested__"] and _comment_only("\n".join(body)):
            count += 1
        i += 1
    return count


def main() -> int:
    if not BASELINE_PATH.is_file():
        print(f"missing baseline: {BASELINE_PATH}", file=sys.stderr)
        return 2
    baseline = int(BASELINE_PATH.read_text(encoding="utf-8").strip())
    total = 0
    for path in SRC.rglob("*"):
        if path.suffix not in {".ts", ".tsx"}:
            continue
        if "__tests__" in path.parts:
            continue
        total += count_empty_catches(path.read_text(encoding="utf-8"))
    if total > baseline:
        print(
            f"empty catch blocks grew: {total} > baseline {baseline}. "
            "Log the failure with noteCaught, or handle it.",
            file=sys.stderr,
        )
        return 1
    print(f"empty catch blocks {total} (baseline {baseline})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
