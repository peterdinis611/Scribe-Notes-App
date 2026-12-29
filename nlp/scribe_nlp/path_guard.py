"""Filesystem guards for sidecar RPC path parameters."""

from __future__ import annotations

from pathlib import Path

from .sandbox import is_sensitive_path


class PathGuardError(ValueError):
    """Raised when an RPC path is not safe to read or write."""


def _reject_raw(raw: str, *, field: str) -> str:
    value = (raw or "").strip()
    if not value:
        raise PathGuardError(f"{field} is required")
    if "\x00" in value:
        raise PathGuardError(f"{field} contains NUL")
    lowered = value.lower()
    if lowered.startswith(("http://", "https://", "file:")):
        raise PathGuardError(f"{field} must be a local filesystem path")
    return value


def resolve_readable_file(raw: str, *, field: str = "sourcePath") -> Path:
    """Return a resolved regular file path, or raise PathGuardError."""
    value = _reject_raw(raw, field=field)
    path = Path(value)
    if not path.is_absolute():
        raise PathGuardError(f"{field} must be an absolute path")
    try:
        resolved = path.resolve(strict=True)
    except (OSError, RuntimeError) as exc:
        raise PathGuardError(f"{field} is not readable") from exc
    if not resolved.is_file():
        raise PathGuardError(f"{field} is not a file")
    if is_sensitive_path(str(resolved)):
        raise PathGuardError(f"{field} is blocked")
    return resolved


def resolve_writable_output(
    raw: str,
    *,
    field: str = "outputPath",
    allowed_suffixes: frozenset[str] | None = None,
) -> Path:
    """Allow writes only under process temp / sandbox home."""
    import os
    import tempfile

    value = _reject_raw(raw, field=field)
    path = Path(value)
    if not path.is_absolute():
        raise PathGuardError(f"{field} must be an absolute path")
    if allowed_suffixes is not None and path.suffix.lower() not in allowed_suffixes:
        raise PathGuardError(f"{field} has an unsupported suffix")

    dest = path if path.exists() else path.parent.resolve() / path.name
    try:
        resolved = dest.resolve()
    except (OSError, RuntimeError) as exc:
        raise PathGuardError(f"{field} is not writable") from exc

    allowed_roots: list[Path] = []
    for candidate in (
        os.environ.get("TMPDIR"),
        os.environ.get("TMP"),
        os.environ.get("TEMP"),
        tempfile.gettempdir(),
        os.environ.get("HOME"),
    ):
        if not candidate:
            continue
        try:
            allowed_roots.append(Path(candidate).expanduser().resolve())
        except OSError:
            continue

    if not any(_is_relative_to(resolved, root) for root in allowed_roots):
        raise PathGuardError(f"{field} must stay under the sidecar temp directory")
    if is_sensitive_path(str(resolved)):
        raise PathGuardError(f"{field} is blocked")
    return resolved


def _is_relative_to(path: Path, root: Path) -> bool:
    try:
        path.relative_to(root)
        return True
    except ValueError:
        return False
