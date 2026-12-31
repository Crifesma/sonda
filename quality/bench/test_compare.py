import unittest
from compare import compare


class Matching(unittest.TestCase):
    def test_duplicate_and_language(self):
        local = {"path": "a.ts", "line": 1, "rule": "js/use-globalthis"}
        remote = dict(local, rule="typescript:S7764")
        others = [dict(remote, line=2), dict(remote, rule="javascript:S7764"),
                  dict(remote, path="b.ts")]
        groups = compare({"issues": [local, local]}, [remote] + others)
        self.assertEqual([sum(c.values()) for c in groups], [1, 1, 3])

    def test_unknown_is_not_equivalent(self):
        issue = {"path": "a.ts", "rule": "unknown"}
        self.assertFalse(compare({"issues": [issue]}, [issue])[0])
