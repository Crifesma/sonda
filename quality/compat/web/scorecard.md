# M3h.5 — matched web scorecard

Use history.py with the hash-pinned Pinia and Zustand histories. Compare
path, line and rule as multisets; the same 49 files and 223 reference labels
on both runs. These are agreement rates, **not** confirmed defect accuracy.
The enlarged table adds 25 unique exact catalog links including zero-hit
rules; inactive checks also count as profile misses. Unmapped labels are
outside these denominators. No assumed compiler options.

| Mapping | Scanner | Matched | Extra | Missed | Precision | Recall |
|---|---|---:|---:|---:|---:|---:|
| M3g | M3g | 26 | 3 | 50 | 89.66% | 34.21% |
| M3g | M3h | 49 | 4 | 27 | 92.45% | 64.47% |
| Expanded | M3g | 107 | 140 | 59 | 43.32% | 64.46% |
| Expanded | M3h | 130 | 141 | 36 | 47.97% | 78.31% |

Only 23 additional matches come from detection changes. Another 81 are
previous findings newly compared. 57 reference labels remain unmapped.
Check nesting thresholds, test contexts and reporting locations before
changing rules: nesting alone accounts for 132 unmatched predictions.

| Rule | Matched | Extra | Missed |
|---|---:|---:|---:|
| js/assignment-in-condition | 8 | 0 | 0 |
| js/code-unit-methods | 1 | 0 | 0 |
| js/comma-operator | 1 | 0 | 0 |
| js/default-param-not-last | 1 | 0 | 0 |
| js/empty-catch | 2 | 0 | 0 |
| js/empty-import-specifiers | 1 | 0 | 1 |
| js/error-without-message | 4 | 0 | 0 |
| js/escaped-backslashes | 4 | 0 | 0 |
| js/exported-mutable | 2 | 0 | 0 |
| js/function-can-move-up | 2 | 2 | 1 |
| js/function-nesting | 5 | 132 | 0 |
| js/identical-functions | 9 | 0 | 1 |
| js/negated-condition-with-else | 5 | 0 | 0 |
| js/nested-ternary | 9 | 0 | 0 |
| js/no-var | 0 | 2 | 0 |
| js/object-assign-spread | 2 | 0 | 0 |
| js/optional-chaining-preferred | 8 | 1 | 0 |
| js/props-not-readonly | 4 | 2 | 0 |
| js/redundant-fragment | 15 | 0 | 0 |
| js/regex-too-complex | 1 | 0 | 0 |
| js/remove-child | 2 | 0 | 0 |
| js/replace-all | 0 | 0 | 5 |
| js/structured-clone | 1 | 0 | 0 |
| js/switch-instead-of-if | 2 | 1 | 0 |
| js/then-property | 3 | 0 | 0 |
| js/unused-import | 4 | 0 | 0 |
| js/use-globalthis | 22 | 1 | 0 |
| js/void-operator | 1 | 0 | 0 |
| ts/optional-and-undefined | 5 | 0 | 0 |
| ts/redundant-type-alias | 1 | 0 | 0 |
| ts/redundant-union-constituent | 4 | 0 | 1 |
| typescript/redundant-assertion | 1 | 0 | 27 |
