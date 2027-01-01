"""Offline controls for the optional graph; run with the M3d.3 worker command."""
import json
import sys
import tempfile
import unittest
from unittest.mock import patch
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
from pathlib import Path

import fixture
from evaluate import native_scan
from relations import GRAPH, inventory, query, snapshot
from semantic import GraphSession, parallel

INTERFACE = "Domain::Domain.IPriceCatalog"
METHOD = INTERFACE + ".GetPrice()"


def kinds(graph, mode, symbol, **options):
    return [edge["kind"] for _, edge in query(graph, mode, symbol, **options)]


class Evidence(unittest.TestCase):
    def test_bindings(self):
        with tempfile.TemporaryDirectory() as tmp, closing(GraphSession(COMMAND)) as session:
            folder = Path(tmp) / "input"
            fixture.generate(folder)
            # The current CLI publishes its own graph. Give the legacy
            # adapter a separate output directory, not a second writer.
            def isolated_scan(root, incremental):
                code, report, _ = native_scan(root, incremental)
                return code, report, Path(tmp)

            with patch("semantic.native_scan", isolated_scan), ThreadPoolExecutor(max_workers=1) as pool:
                native, reply, summary, run = parallel(pool, session, folder)
            self.assertEqual(native[0], 3)
            self.assertIn(GRAPH, summary)
            graph = json.loads((run / GRAPH).read_bytes())
            self.assertFalse(graph["partial"])
            self.assertEqual(len(graph["edges"]), 13)
            self.assertEqual(kinds(graph, "consumers", METHOD), ["calls"])
            self.assertEqual(kinds(graph, "consumers", INTERFACE), ["injects"])
            self.assertEqual(kinds(graph, "implementations", "IPriceCatalog"), ["implements"])
            self.assertEqual(kinds(graph, "dependencies", "project:Composition"), ["project"] * 3)
            self.assertIn("injects", kinds(graph, "impact", "PriceCatalog"))
            self.assertEqual(len(kinds(graph, "impact", METHOD, limit=1)), 1)
            with self.assertRaises(ValueError):
                kinds(graph, "consumers", "GetPrice")
            before = inventory(folder)
            self.assertTrue(session.inspect(folder, before)["reused"])
            fixture.mutate(folder, "api")
            with self.assertRaises(ValueError):
                snapshot(inventory(folder), before, native[1], reply, run)
            changed = session.inspect(folder, inventory(folder))
            self.assertFalse(changed["reused"])
            self.assertEqual(changed["errors"], ["CS1061"])
            self.assertNotIn("calls", [e["kind"] for e in changed["edges"]])

    def test_cycle_and_limits(self):
        graph = {"edges": [
            {"source": a, "target": b, "file": "x.cs", "kind": "calls", "line": 1}
            for a, b in (("a", "b"), ("b", "a"))
        ]}
        self.assertEqual(len(kinds(graph, "impact", "a", depth=8)), 2)
        self.assertEqual(len(kinds(graph, "impact", "a", depth=1)), 1)
        for options in ({"depth": 0}, {"limit": 201}):
            with self.assertRaises(ValueError):
                kinds(graph, "impact", "a", **options)


if __name__ == "__main__":
    COMMAND = sys.argv[1:]
    unittest.main(argv=sys.argv[:1])
