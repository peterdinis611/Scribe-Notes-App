from __future__ import annotations

import os
import tempfile
import unittest
from pathlib import Path

from scribe_nlp.path_guard import PathGuardError, resolve_readable_file, resolve_writable_output
from scribe_nlp.server import handle_request


class PathGuardTests(unittest.TestCase):
    def test_rejects_relative_and_url(self) -> None:
        with self.assertRaises(PathGuardError):
            resolve_readable_file("notes.xml")
        with self.assertRaises(PathGuardError):
            resolve_readable_file("https://example.com/a.xml")

    def test_reads_absolute_temp_file(self) -> None:
        with tempfile.NamedTemporaryFile("w", delete=False) as handle:
            handle.write("ok")
            path = handle.name
        try:
            resolved = resolve_readable_file(path)
            self.assertTrue(resolved.is_file())
        finally:
            os.unlink(path)

    def test_output_must_stay_in_temp(self) -> None:
        with self.assertRaises(PathGuardError):
            resolve_writable_output("/etc/passwd.jpg", allowed_suffixes=frozenset({".jpg"}))
        dest = Path(tempfile.gettempdir()) / "scribe-thumb.jpg"
        resolved = resolve_writable_output(str(dest), allowed_suffixes=frozenset({".jpg", ".jpeg"}))
        self.assertEqual(resolved.suffix, ".jpg")

    def test_rpc_rejects_relative_source_path(self) -> None:
        response = handle_request(
            {
                "jsonrpc": "2.0",
                "id": 1,
                "method": "xml_to_tiptap",
                "params": {"sourcePath": "relative.xml"},
            }
        )
        self.assertIn("error", response)


if __name__ == "__main__":
    unittest.main()
