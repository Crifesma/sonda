"""Boundary controls for the offline evidence gate."""
import unittest
from regression_gate import check


def sample():
    cold = [{"home": str(i), "ms": 34999, "peak_mib": 256, "native": True,
             "diagnostics": True, "graph": True} for i in range(3)]
    contexts = {name: {"bytes": 4096, "tokens": 1200, "json_tokens": 9000}
                for name in ("pinia", "zustand", "react", "vue")}
    return {"cold": cold, "contexts": contexts, "web_parity": True,
            "base_edges": True, "call_controls": True}


class GateTests(unittest.TestCase):
    def test_boundary(self):
        self.assertEqual(check(sample()), [])

    def test_each_trial_is_required(self):
        for field, value in (("ms", 35000), ("peak_mib", 256.01),
                             ("ms", float("nan")), ("graph", False),
                             ("native", False), ("diagnostics", False), ("home", "0")):
            with self.subTest(field=field):
                evidence = sample()
                evidence["cold"][2][field] = value
                self.assertTrue(check(evidence))

    def test_context_and_web_coverage(self):
        for field in ("web_parity", "base_edges", "call_controls"):
            evidence = sample()
            evidence[field] = False
            self.assertTrue(check(evidence))
        evidence = sample()
        evidence["contexts"]["vue"]["tokens"] = 9000
        self.assertTrue(check(evidence))
        del evidence["contexts"]["vue"]
        self.assertTrue(check(evidence))


if __name__ == "__main__":
    unittest.main()
