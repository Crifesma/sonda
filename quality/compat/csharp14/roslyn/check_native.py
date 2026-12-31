"""Compare opt-in native caching with clean scans on a disposable M3 fixture."""
import json
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import fixture
from evaluate import fields


def native_scan(root, incremental=False):
    args = [os.environ["QUALITY_BIN"], "scan", root]
    if incremental:
        args.append("--incremental")
    result = subprocess.run(args, capture_output=True, text=True, timeout=120)
    if result.returncode not in (0, 1, 3):
        raise RuntimeError(result.stderr)
    path = next(line.removeprefix("Informe: ") for line in result.stderr.splitlines()
                if line.startswith("Informe: "))
    report = json.loads(Path(path).with_name("result.json").read_bytes())
    return result.returncode, report


class NativeParity(unittest.TestCase):
    def compare(self):
        code, report = native_scan(self.root, incremental=True)
        reference, full = native_scan(self.root)
        self.assertEqual(code, reference)
        self.assertEqual(fields(report), fields(full))
        self.assertEqual(report["quality"]["status"], full["quality"]["status"])
        return report

    def entries(self):
        return {p: p.stat().st_mtime_ns for p in self.home.rglob("*.tok")}

    def edit(self):
        path = self.root / fixture.EDITS["api"][0]
        original = path.read_bytes()
        before = path.stat()
        entries = self.entries()
        self.assertEqual(len(entries), 5)
        path.write_bytes(original.replace(b"GetPrice", b"GetValue"))
        os.utime(path, ns=(before.st_atime_ns, before.st_mtime_ns))
        self.assertEqual(before.st_size, path.stat().st_size)
        self.compare()
        reused = entries.items() & self.entries().items()
        self.assertEqual(len(reused), 4)
        path.write_bytes(original)
        self.compare()

    def changes(self):
        extra = self.root / "Domain/Item0.cs"
        moved = extra.rename(extra.with_name("Moved.cs"))
        self.compare()
        moved.unlink()
        self.compare()
        web = self.root / "Web"
        web.mkdir()
        script = web / "Legacy.ts"
        script.write_text("const endpoint = 'http://example.invalid';", encoding="utf8")
        self.assertTrue(self.compare()["hotspots"])
        script.unlink()
        self.assertFalse(self.compare()["hotspots"])

    def test_edits(self):
        with tempfile.TemporaryDirectory() as scratch:
            self.root = Path(scratch).resolve() / "Solution"
            self.home = self.root.parent / "Home"
            pack = self.home / "packs/sonda-0.4.1-m3"
            pack.mkdir(parents=True)
            shutil.copy2(os.environ["SONDA_BIN"], pack / "sonda")
            fixture.generate(self.root, 1)
            with patch.dict(os.environ, QUALITY_HOME=str(self.home)):
                self.compare()
                self.edit()
                self.changes()


if __name__ == "__main__":
    unittest.main()
