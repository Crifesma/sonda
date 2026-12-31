"""Check incremental semantic results against forced full builds, never the native CLI."""
import json
import os
import sys
import tempfile
import unittest
from contextlib import closing
from pathlib import Path

import fixture
from bounded import Session
from relations import inventory
from semantic import GraphSession


EXTRA = "Application/Extra.cs"


def canonical(reply):
    # Retain duplicates, complete locations and overload signatures.
    return {key: sorted(json.dumps(item, sort_keys=True) for item in reply[key])
            for key in ("errors", "diagnostics", "edges", "projects")}


class Parity(unittest.TestCase):
    def compare(self, label, errors=()):
        actual = self.incremental.inspect(self.root, inventory(self.root))
        oracle = self.full.analyze(self.root, None)
        self.assertEqual(canonical(actual), canonical(oracle), label)
        self.assertEqual(actual["errors"], sorted(errors), label)
        self.assertEqual(actual["files"], oracle["files"], label)
        return actual

    def source_changes(self):
        self.assertEqual(self.compare("clean")["parsed"], 4)
        self.assertEqual(self.compare("unchanged")["rebuilt"], [])
        extra = self.root / EXTRA
        extra.write_text("namespace Application; public class Extra { public int Read() => 1; }",
                         encoding="utf8")
        added = self.compare("added")
        self.assertEqual(set(added["rebuilt"]), {"Application", "Composition"})
        self.assertEqual(added["parsed"], 1)
        self.assertTrue(any(e["file"] == EXTRA for e in added["edges"]))
        extra.unlink()
        removed = self.compare("deleted")
        self.assertEqual(removed["parsed"], 0)
        self.assertFalse(any(e["file"] == EXTRA for e in removed["edges"]))

        # A size/mtime cache would miss the valid-to-invalid API edit.
        path = self.root / fixture.EDITS["api"][0]
        before = path.stat()
        path.write_bytes(path.read_bytes().replace(b"GetPrice", b"GetValue"))
        self.assertEqual(before.st_size, path.stat().st_size)
        os.utime(path, ns=(before.st_atime_ns, before.st_mtime_ns))
        self.assertEqual(len(self.compare("same size and mtime", ["CS1061"])["rebuilt"]), 2)
        retired = self.compare("unchanged invalid", ["CS1061"])
        self.assertEqual(retired["retired"], "age")
        restarted = self.compare("first after retirement", ["CS1061"])
        self.assertTrue(restarted["first"])
        self.assertGreater(restarted["generation"], retired["generation"])
        path.write_text(fixture.SOURCES[fixture.EDITS["api"][0]], encoding="utf8")
        self.compare("fixed after restart")

    def topology_changes(self):
        # Domain remains reachable transitively, but the direct graph edge must disappear.
        project = self.root / "Composition/Composition.csproj"
        original = project.read_text(encoding="utf8")
        project.write_text("".join(line for line in original.splitlines(keepends=True)
                                   if "../Domain/" not in line), encoding="utf8")
        reduced = self.compare("removed direct reference")
        self.assertFalse(any(edge["source"] == "project:Composition"
                             and edge["target"] == "project:Domain" for edge in reduced["edges"]))
        project.write_text(original, encoding="utf8")
        self.compare("restored reference")

        domain = self.root / "Domain/Domain.csproj"
        original = domain.read_text(encoding="utf8")
        cycle = '<ItemGroup><ProjectReference Include="../Application/Application.csproj" /></ItemGroup>'
        domain.write_text(original.replace("</Project>", cycle + "</Project>"), encoding="utf8")
        with self.assertRaises(ValueError):
            self.incremental.inspect(self.root, inventory(self.root))
        with self.assertRaises(ValueError):
            self.full.analyze(self.root, None)
        domain.write_text(original, encoding="utf8")
        self.compare("recovered from cycle")

    def cross_assembly(self):
        for case in ("internal", "di"):
            path = fixture.EDITS[case][0]
            fixture.mutate(self.root, case)
            self.compare(case, [fixture.MUTATIONS[case]])
            (self.root / path).write_text(fixture.SOURCES[path], encoding="utf8")
            self.compare("repaired " + case)
        self.incremental.close()
        self.assertTrue(self.compare("explicit reset")["first"])

    def test_parity(self):
        with tempfile.TemporaryDirectory() as tmp, closing(GraphSession(COMMAND, lifetime=6)) as inc, \
                closing(Session(COMMAND, lifetime=6)) as full:
            self.root = Path(tmp) / "Fixture"
            fixture.generate(self.root)
            self.incremental, self.full = inc, full
            self.source_changes()
            self.topology_changes()
            self.cross_assembly()


if __name__ == "__main__":
    COMMAND = sys.argv[1:]
    if not COMMAND or COMMAND[-1] != "--graph":
        raise SystemExit("Supply the graph worker command ending in --graph")
    unittest.main(argv=sys.argv[:1])
