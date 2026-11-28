#!/usr/bin/env python3
"""CI: app version has one source, package.json. Docs and hosts must match it."""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def short_version(version: str) -> str:
    parts = version.split(".")
    if len(parts) >= 2:
        return f"{parts[0]}.{parts[1]}"
    return version


def main() -> int:
    version = json.loads((ROOT / "package.json").read_text(encoding="utf-8"))["version"]
    if not re.fullmatch(r"\d+\.\d+\.\d+", version):
        print(f"package.json version is not semver: {version}", file=sys.stderr)
        return 1

    short = short_version(version)
    errors: list[str] = []

    app_version = (ROOT / "src/lib/app-version.ts").read_text(encoding="utf-8")
    if f"export const APP_VERSION = '{version}'" not in app_version:
        errors.append(f"src/lib/app-version.ts is not '{version}'")

    tauri = json.loads((ROOT / "src-tauri/tauri.conf.json").read_text(encoding="utf-8"))
    if tauri.get("version") != version:
        errors.append(f"src-tauri/tauri.conf.json version is {tauri.get('version')!r}")

    for cargo in [ROOT / "src-tauri/Cargo.toml", *sorted((ROOT / "crates").glob("*/Cargo.toml"))]:
        text = cargo.read_text(encoding="utf-8")
        match = re.search(r'(?m)^version = "([^"]+)"', text)
        if not match or match.group(1) != version:
            found = match.group(1) if match else "missing"
            errors.append(f"{cargo.relative_to(ROOT)} version is {found}")

    user_agent = (ROOT / "crates/scribe-apis/src/http.rs").read_text(encoding="utf-8")
    if f"ScribeNotes/{version}" not in user_agent:
        errors.append("crates/scribe-apis/src/http.rs USER_AGENT does not include the app version")

    sys.path.insert(0, str(ROOT / "python-ui"))
    from scribe_ui.version import APP_VERSION  # noqa: E402

    if APP_VERSION != version:
        errors.append(f"python-ui scribe_ui.version.APP_VERSION is {APP_VERSION!r}")

    for readme in (ROOT / "README.md", ROOT / "README.sk.md"):
        text = readme.read_text(encoding="utf-8")
        if f"Scribe {short}" not in text:
            errors.append(f"{readme.name} does not mention Scribe {short}")

    if errors:
        print("version drift:", file=sys.stderr)
        for item in errors:
            print(f"  - {item}", file=sys.stderr)
        return 1
    print(f"version {version} matches package.json, hosts, and READMEs")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
