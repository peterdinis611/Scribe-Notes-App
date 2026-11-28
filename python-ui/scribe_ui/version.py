"""App version chrome. Installed package wins; otherwise package.json at the repo root."""

from __future__ import annotations

import json
from importlib import metadata
from pathlib import Path
from typing import TypedDict


def _checkout_version() -> str:
    pkg = Path(__file__).resolve().parents[2] / "package.json"
    try:
        version = json.loads(pkg.read_text(encoding="utf-8")).get("version")
    except (OSError, json.JSONDecodeError):
        version = None
    if isinstance(version, str) and version:
        return version
    return "0.0.0"


def _package_version() -> str:
    checkout = _checkout_version()
    if checkout != "0.0.0":
        return checkout
    try:
        return metadata.version("scribe-python-ui")
    except metadata.PackageNotFoundError:
        return checkout


APP_VERSION: str = _package_version()


def short_version_of(version: str) -> str:
    parts = version.split(".")
    if len(parts) >= 2:
        return f"{parts[0]}.{parts[1]}"
    if parts:
        return parts[0]
    return version


def short_version() -> str:
    return short_version_of(APP_VERSION)


class AppVersionInfo(TypedDict):
    version: str
    shortVersion: str


def app_version_info() -> AppVersionInfo:
    return {
        "version": APP_VERSION,
        "shortVersion": short_version(),
    }
