"""Synthetic tests for coordinate matching."""

import unittest

from metrics import aggregate, compare_issues, score_report


RULE = "rule/a"
NESTING = "js/function-nesting"
APP = "src/app.ts"
ASSERTION = "typescript/redundant-assertion"
SONAR_ASSERTION = "typescript:S4325"
SOURCE = "src/a.ts"
VENDOR_A = "vendor/rule-a"
VENDOR_B = "vendor/rule-b"

def issue(path, rule, line):
    return {"path": path, "rule": rule, "line": line}


class CompareIssuesTests(unittest.TestCase):
    def test_exact_coordinates_are_true_positives(self):
        predicted = [issue(APP, RULE, 4)]
        reference = [issue(APP, RULE, 4)]

        result = compare_issues(predicted, reference)

        self.assertEqual(
            result[RULE],
            {"tp": 1, "fp": 0, "fn": 0, "precision": 1.0, "recall": 1.0},
        )

    def test_only_explicit_rule_alias_pairs_match(self):
        predicted = [
            issue(APP, SONAR_ASSERTION, 8),
            issue("src/app.js", "typescript:S7748", 12),
        ]
        reference = [
            issue(APP, ASSERTION, 8),
            issue("src/app.js", "js/number-literal-format", 12),
        ]

        result = compare_issues(predicted, reference)

        self.assertEqual(result[ASSERTION]["tp"], 1)
        self.assertEqual(result["js/number-literal-format"]["tp"], 1)
        self.assertNotIn(SONAR_ASSERTION, result)
        self.assertNotIn("typescript:S7748", result)

    def test_same_path_and_line_do_not_match_unmapped_rules(self):
        predicted = [issue(APP, VENDOR_A, 5)]
        reference = [issue(APP, VENDOR_B, 5)]

        result = compare_issues(predicted, reference)

        self.assertEqual(result[VENDOR_A]["fp"], 1)
        self.assertEqual(result[VENDOR_A]["tp"], 0)
        self.assertEqual(result[VENDOR_B]["fn"], 1)
        self.assertEqual(result[VENDOR_B]["tp"], 0)

    def test_coordinate_multisets_count_duplicate_excess_as_errors(self):
        predicted = [
            issue(APP, RULE, 4),
            issue(APP, RULE, 4),
            issue(APP, RULE, 4),
        ]
        reference = [issue(APP, RULE, 4), issue(APP, RULE, 4)]

        result = compare_issues(predicted, reference)

        self.assertEqual(result[RULE], {"tp": 2, "fp": 1, "fn": 0, "precision": 2 / 3, "recall": 1.0})

    def test_aliases_still_require_matching_path_and_line(self):
        predicted = [issue(SOURCE, SONAR_ASSERTION, 9)]
        reference = [issue("src/b.ts", ASSERTION, 9)]

        result = compare_issues(predicted, reference)

        self.assertEqual(
            result[ASSERTION],
            {"tp": 0, "fp": 1, "fn": 1, "precision": 0.0, "recall": 0.0},
        )

    def test_zero_denominators_are_undefined(self):
        predicted_only = compare_issues([issue(SOURCE, RULE, 1)], [])
        reference_only = compare_issues([], [issue(SOURCE, RULE, 1)])
        empty = compare_issues([], [])

        self.assertIsNone(predicted_only[RULE]["recall"])
        self.assertEqual(predicted_only[RULE]["precision"], 0.0)
        self.assertIsNone(reference_only[RULE]["precision"])
        self.assertEqual(reference_only[RULE]["recall"], 0.0)
        self.assertEqual(empty, {})

    def test_unmapped_findings_are_not_false_positives(self):
        report = {"issues": [issue("a.ts", "js/other", 1)],
                  "quality": {"web": {"findings": [issue("a.ts", ASSERTION, 2)]}}}
        reference = [issue("a.ts", SONAR_ASSERTION, 2), issue("a.ts", "typescript:S901", 3)]
        result = score_report(report, reference)
        self.assertEqual(result["unmapped_predictions"], {"js/other": 1})
        self.assertEqual(result["unmapped_reference"], {"typescript:S901": 1})
        self.assertEqual(result["compared"][ASSERTION]["tp"], 1)

    def test_profile_gaps_and_unpaired_locations_remain_visible(self):
        result = compare_issues(
            [issue(APP, NESTING, 5), issue(APP, NESTING, 6)],
            [issue(APP, "typescript:S2004", 5), issue(APP, "typescript:S7781", 7)],
        )
        self.assertEqual(result[NESTING]["tp"], 1)
        self.assertEqual(result[NESTING]["fp"], 1)
        self.assertEqual(result["js/replace-all"]["fn"], 1)

    def test_pooled_coordinates_are_weighted_and_ignore_unmapped_labels(self):
        report = {"issues": [issue(APP, NESTING, 1), issue(APP, NESTING, 2),
                             issue(APP, NESTING, 2), issue(APP, VENDOR_A, 3)],
                  "quality": {"web": {"findings": []}}}
        labels = [issue(APP, "typescript:S2004", line) for line in (1, 2)]
        labels.extend([issue(APP, SONAR_ASSERTION, 4), issue(APP, VENDOR_B, 3)])
        result = score_report(report, labels)["aggregate"]
        self.assertEqual(result, {"tp": 2, "fp": 1, "fn": 1, "precision": 2/3, "recall": 2/3})
        self.assertIsNone(aggregate([])["precision"])
        self.assertIsNone(aggregate([])["recall"])

    def test_malformed_issue_is_rejected(self):
        with self.assertRaises(ValueError):
            compare_issues([{"path": SOURCE, "rule": RULE}], [])


if __name__ == "__main__":
    unittest.main()
