"""XML import hardening: reject DTD / entity declarations (XXE).

Mirrors Rust ``scribe_core::xml_safety::reject_xml_dtd``.
"""

from __future__ import annotations


class XmlSafetyError(ValueError):
    """Raised when XML contains a DTD or entity declaration."""


def reject_xml_dtd(xml: str | bytes) -> None:
    if isinstance(xml, bytes):
        probe = xml.decode("utf-8", errors="replace")
    else:
        probe = xml
    lowered = probe.lower()
    if "<!doctype" in lowered or "<!entity" in lowered:
        raise XmlSafetyError("XML DOCTYPE / ENTITY declarations are not allowed")
