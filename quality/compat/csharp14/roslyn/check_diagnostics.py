"""Verify exact overlap, separate evidence and edits using both real scanners."""
import json
import sys
import tempfile
import unittest
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
from pathlib import Path

import fixture
from diagnostics import OUTPUT, consolidate, inline
from semantic import GraphSession, parallel

PROBE = """namespace Domain;
public static class Probe
{
    public static bool Matches(int number)
    {
        int unused = 42;
        /* 😀 */ number = number; number = number;
        return number == number;
    }
}
"""


class Reconciliation(unittest.TestCase):
    def test_identity(self):
        native = {"rule": "cs/self-assignment", "path": "A/X.cs", "line": 2, "column": 7}
        compiler = {"Id": "CS1717", "Project": "A", "File": "X.cs", "Line": 2,
                    "CharacterColumn": 7, "Severity": "Warning"}
        self.assertEqual(len(consolidate([native] * 2, [compiler] * 2)), 1)
        for delta in ({"Id": "CS1718"}, {"Project": "B"}, {"Line": 3},
                      {"CharacterColumn": 8}, {"Severity": "Error"}):
            self.assertEqual(len(consolidate([native], [compiler | delta])), 2)
        ambiguous = [compiler, compiler | {"Message": "another message"}]
        self.assertEqual(len(consolidate([native], ambiguous)), 3)
        self.assertNotIn("\n", inline("code`\n# heading"))

    def test_real_scans(self):
        with tempfile.TemporaryDirectory() as tmp, closing(GraphSession(COMMAND)) as session:
            folder = Path(tmp) / "Fixture"
            fixture.generate(folder)
            source = folder / "Domain/Probe.cs"
            source.write_text(PROBE, encoding="utf8")
            with ThreadPoolExecutor(max_workers=1) as pool:
                native, reply, summary, run = parallel(pool, session, folder)
                data = json.loads((run / OUTPUT).read_bytes())
                self.assertEqual(len(native[1]["issues"]), 4)
                self.assertEqual(len(reply["diagnostics"]), 4)
                self.assertEqual(len(data["findings"]), 4)
                self.assertEqual(summary.count(" + Roslyn "), 4)
                self.assertTrue(all(item["matched_rule"] for item in data["findings"]))
                self.assertEqual(len(json.loads((run / "result.json").read_bytes())["issues"]), 4)
                source.write_text("namespace Domain; public class Example { public int Id => 1; }\n")
                fixture.mutate(folder, "api")
                _, changed, updated, _ = parallel(pool, session, folder)
                self.assertFalse(changed["reused"])
                self.assertIn("CS1061", updated)
                self.assertNotIn("CS1717", updated)


if __name__ == "__main__":
    COMMAND = sys.argv[1:]
    unittest.main(argv=sys.argv[:1])
