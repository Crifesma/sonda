"""Measure coordinate agreement with a reference, not ground-truth accuracy."""

from collections import Counter
from collections.abc import Iterable, Mapping


# Catalog-based comparison candidates, not assertions of equivalent behavior.
_RULE_CANONICAL = {
    "typescript:S878": "js/comma-operator",
    "typescript:S1121": "js/assignment-in-condition",
    "typescript:S1301": "js/switch-instead-of-if",
    "typescript:S1788": "js/default-param-not-last",
    "typescript:S2004": "js/function-nesting",
    "typescript:S2486": "js/empty-catch",
    "typescript:S3735": "js/void-operator",
    "typescript:S4144": "js/identical-functions",
    "typescript:S4782": "ts/optional-and-undefined",
    "typescript:S5843": "js/regex-too-complex",
    "typescript:S6564": "ts/redundant-type-alias",
    "typescript:S6571": "ts/redundant-union-constituent",
    "typescript:S6661": "js/object-assign-spread",
    "typescript:S6749": "js/redundant-fragment",
    "typescript:S6759": "js/props-not-readonly",
    "typescript:S6861": "js/exported-mutable",
    "typescript:S7721": "js/function-can-move-up",
    "typescript:S7722": "js/error-without-message",
    "typescript:S7739": "js/then-property",
    "typescript:S7758": "js/code-unit-methods",
    "typescript:S7762": "js/remove-child",
    "typescript:S7780": "js/escaped-backslashes",
    "typescript:S7781": "js/replace-all",
    "typescript:S7784": "js/structured-clone",
    "typescript:S7787": "js/empty-import-specifiers",
    "typescript:S4325": "typescript/redundant-assertion",
    "js/redundant-cast": "typescript/redundant-assertion",
    "typescript:S7735": "js/negated-condition-with-else",
    "typescript:S7748": "js/number-literal-format",
    "typescript:S7764": "js/use-globalthis",
    "typescript:S1481": "js/unused-variable",
    "typescript:S1128": "js/unused-import",
    "typescript:S1854": "js/unused-assignment",
    "typescript:S3504": "js/no-var",
    "typescript:S3358": "js/nested-ternary",
    "typescript:S6582": "js/optional-chaining-preferred",
    "typescript:S6551": "js/missing-to-string",
}

RuleMetrics = dict[str, int | float | None]


def _canonical_rule(rule: str) -> str:
    """Map only explicitly supported rule aliases to a stable metric key."""
    return _RULE_CANONICAL.get(rule, rule)


def _issue_multiset(issues: Iterable[Mapping[str, object]]) -> Counter:
    """Validate normalized records and return their coordinate multiset."""
    coordinates = Counter()
    for index, issue in enumerate(issues):
        try:
            path = issue["path"]
            rule = issue["rule"]
            line = issue["line"]
        except (KeyError, TypeError) as error:
            raise ValueError(
                "issue at index {} must contain path, rule, and line".format(index)
            ) from error

        if not isinstance(path, str) or not isinstance(rule, str) or not path or not rule:
            raise ValueError(
                "issue at index {} must have string path and rule".format(index)
            )
        if not isinstance(line, int) or isinstance(line, bool) or line < 1:
            raise ValueError("issue at index {} must have an integer line".format(index))

        coordinates[(path, _canonical_rule(rule), line)] += 1
    return coordinates


def _ratio(numerator: int, denominator: int) -> float | None:
    """Return a ratio, or None when its denominator is zero."""
    if denominator == 0:
        return None
    return numerator / denominator


def compare_issues(
    predicted: Iterable[Mapping[str, object]],
    reference: Iterable[Mapping[str, object]],
) -> dict[str, RuleMetrics]:
    """Compare predicted issues against a reference using coordinate multisets.

    A true positive is one predicted occurrence paired with one reference
    occurrence at the same path and line and with the same canonical rule.
    Duplicate records are counted independently. Per-rule precision is
    ``TP / (TP + FP)`` and recall is ``TP / (TP + FN)``; an empty denominator
    produces ``None`` rather than an invented zero.

    Unmapped rules must not be included in aggregate scores.
    """
    predicted_counts = _issue_multiset(predicted)
    reference_counts = _issue_multiset(reference)

    predicted_by_rule = Counter()
    reference_by_rule = Counter()
    true_positive_by_rule = Counter()

    for (_, rule, _), count in predicted_counts.items():
        predicted_by_rule[rule] += count
    for (_, rule, _), count in reference_counts.items():
        reference_by_rule[rule] += count
    for coordinate in predicted_counts.keys() | reference_counts.keys():
        rule = coordinate[1]
        true_positive_by_rule[rule] += min(
            predicted_counts[coordinate], reference_counts[coordinate]
        )

    results: dict[str, RuleMetrics] = {}
    for rule in sorted(set(predicted_by_rule) | set(reference_by_rule)):
        true_positives = true_positive_by_rule[rule]
        predicted_total = predicted_by_rule[rule]
        reference_total = reference_by_rule[rule]
        false_positives = predicted_total - true_positives
        false_negatives = reference_total - true_positives
        results[rule] = _metrics(true_positives, false_positives, false_negatives)
    return results


def _metrics(tp, fp, fn):
    return {"tp": tp, "fp": fp, "fn": fn,
            "precision": _ratio(tp, tp + fp), "recall": _ratio(tp, tp + fn)}


def aggregate(rows):
    """Pool matched and unmatched occurrences, never average rule ratios."""
    matched = extra = missed = 0
    for row in rows:
        matched += row["tp"]
        extra += row["fp"]
        missed += row["fn"]
    return _metrics(matched, extra, missed)


def score_report(report, labels):
    """Compare explicit candidate pairs and report everything outside the mapping."""
    predictions = report["issues"] + report["quality"]["web"]["findings"]
    supported = set(_RULE_CANONICAL.values()) | {"js/redundant-cast"}
    predicted = [item for item in predictions if item["rule"] in supported]
    reference = [item for item in labels if item["rule"].startswith("typescript:")
                 and item["rule"] in _RULE_CANONICAL]
    compared = compare_issues(predicted, reference)
    return {
        "unmapped_predictions": dict(Counter(item["rule"] for item in predictions
                                              if item["rule"] not in supported)),
        "unmapped_reference": dict(Counter(item["rule"] for item in labels
                                            if item["rule"] not in _RULE_CANONICAL)),
        "compared": compared,
        "aggregate": aggregate(compared.values()),
    }
