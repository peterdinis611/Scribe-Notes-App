"""Process-level FS guard when SCRIBE_NLP_SANDBOX=1.

Complements the Rust spawn (env_clear + optional macOS seatbelt). This is
defense-in-depth only — compromised native extensions can still bypass it.
"""

from __future__ import annotations

import builtins
import io
import os
from pathlib import Path

_SENSITIVE_SUBSTR = (
    "/.ssh/",
    "/.gnupg/",
    "/.aws/",
    "/.kube/",
    "/.docker/",
    "/Library/Keychains/",
    "/Library/Cookies/",
    "/etc/shadow",
    "/etc/sudoers",
    "Application Support/com.scribe.app/scribe.db",
    "Application Support/com.scribe.app/scribe-agent.db",
    "Application Support/com.scribe.app/scribe-audit.db",
    "Application Support/com.scribe.app/scribe-audit",
)

_SENSITIVE_NAMES = frozenset(
    {
        "id_rsa",
        "id_dsa",
        "id_ecdsa",
        "id_ed25519",
        "authorized_keys",
        "known_hosts",
    }
)


def sandbox_enabled() -> bool:
    value = os.environ.get("SCRIBE_NLP_SANDBOX", "").strip().lower()
    return value in {"1", "true", "yes", "on"}


def _normalize(path: str | os.PathLike[str] | int) -> str | None:
    if isinstance(path, int):
        return None
    try:
        return str(Path(path).expanduser().resolve())
    except OSError:
        return str(path)


def is_sensitive_path(resolved: str) -> bool:
    lowered = resolved.replace("\\", "/")
    if any(token in lowered for token in _SENSITIVE_SUBSTR):
        return True
    name = Path(lowered).name
    return name in _SENSITIVE_NAMES


def _is_sensitive(resolved: str) -> bool:
    return is_sensitive_path(resolved)


_original_open = builtins.open
_original_io_open = io.open
_original_os_open = os.open


def _deny_if_sensitive(file) -> None:  # type: ignore[no-untyped-def]
    resolved = _normalize(file)
    if resolved is not None and is_sensitive_path(resolved):
        raise PermissionError("SCRIBE_NLP_SANDBOX blocked access to a sensitive path")


def _sandboxed_open(file, *args, **kwargs):  # type: ignore[no-untyped-def]
    _deny_if_sensitive(file)
    return _original_open(file, *args, **kwargs)


def _sandboxed_io_open(file, *args, **kwargs):  # type: ignore[no-untyped-def]
    _deny_if_sensitive(file)
    return _original_io_open(file, *args, **kwargs)


def _sandboxed_os_open(path, flags, mode=0o777, *, dir_fd=None):  # type: ignore[no-untyped-def]
    if dir_fd is None:
        _deny_if_sensitive(path)
    return _original_os_open(path, flags, mode, dir_fd=dir_fd)


def install_sandbox_guards() -> bool:
    """Install open/io.open/os.open guards. Idempotent. Returns True when armed."""
    if not sandbox_enabled():
        return False
    if getattr(builtins.open, "__scribe_nlp_sandbox__", False):
        return True
    wrapped = _sandboxed_open
    wrapped.__scribe_nlp_sandbox__ = True  # type: ignore[attr-defined]
    builtins.open = wrapped  # type: ignore[assignment]
    io.open = _sandboxed_io_open  # type: ignore[assignment]
    os.open = _sandboxed_os_open  # type: ignore[assignment]
    return True
