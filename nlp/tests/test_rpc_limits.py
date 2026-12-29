from __future__ import annotations

import io
import unittest

from scribe_nlp.server import read_bounded_rpc_line


class RpcLimitTests(unittest.TestCase):
    def test_reads_normal_line(self) -> None:
        stream = io.BytesIO(b'{"jsonrpc":"2.0"}\n{"id":2}\n')
        self.assertEqual(read_bounded_rpc_line(stream, max_bytes=64), '{"jsonrpc":"2.0"}\n')
        self.assertEqual(read_bounded_rpc_line(stream, max_bytes=64), '{"id":2}\n')
        self.assertIsNone(read_bounded_rpc_line(stream, max_bytes=64))

    def test_rejects_oversized_line_and_realigns(self) -> None:
        stream = io.BytesIO(b"x" * 20 + b"\n" + b'{"ok":true}\n')
        with self.assertRaises(OverflowError):
            read_bounded_rpc_line(stream, max_bytes=8)
        self.assertEqual(read_bounded_rpc_line(stream, max_bytes=32), '{"ok":true}\n')


if __name__ == "__main__":
    unittest.main()
