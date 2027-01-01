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

## M3i.5 — independent source-only replay

Pinned plain .ts/.tsx/.vue exports, no package installs or target execution.
Run `python3 compat/web/benchmark.py EXPORT PACK MANIFEST_SHA256` with a
verified CLI and packs. Manifest = history.inventory serialized with sorted
keys, indent 2 and final LF (paths relative to each export root).

- react-hook-form/react-hook-form ef617fcb8bcb66e5f3ba11d0439280283ee18053,
  src/ retained, react, 290 files,
  ba0d8794fcbe1c004d4e8be98e70134966659b6cdfd89151e2b3cbfa6ddd60e9
- element-plus/element-plus 58706992265f9b6a80a4fb61b79b584cf37e38e0,
  packages/components/ retained, vue, 1068 files,
  d09754f291addf6c91a0c6970a712850b31e39248987833ddb1588a70a18bc25

Local SonarQube indexed and analyzed 1406 files (49 original + 1357 new).
Excluded declarations from paired scoring; indexed membership inferred from
scanner counts and inputs, not an API inventory. Dedicated fixture gate
failed, separate from the fork. Same mappings as M3h; no matching by
message. New exports only, tuples are matched / extra / missed:

| Fixture | M3h | M3i.4 | M3i.5 |
|---|---:|---:|---:|
| React | 309/1164/190 | 310/1164/189 | 313/234/186 |
| Vue | 385/291/481 | 396/97/470 | 396/97/470 |

Global test environments need a runner signal, suite and assertion calls,
and no discovered local binding of the candidate name. Memoize per source.
Nesting ended at 5/0/0 on each export. The React fixture informed this
correction and is now a regression set, not an untouched holdout.
No matches on 120 + 301 S4325 labels. Supplemental observations (766
React, 7 Vue) are not equivalent to mapped labels. All 766 React
observations were on test paths; review hook context before enforcing.
Cold/warm stable reports and graph edges equal, 1358/1358 web files
reused, no skipped files. No source or scanner credentials checked in.

## M3i.6 — pooled regression

Sum coordinate counts across projects before dividing. Unmapped
predictions and reference rules are excluded, not treated as successes.
The 1531 mapped reference occurrences are fixed across both releases.

| Four exports | Matched | Extra | Missed | Relative precision | Relative recall |
|---|---:|---:|---:|---:|---:|
| M3h | 824 | 1596 | 707 | 34.05% | 53.82% |
| M3i | 844 | 340 | 687 | 71.28% | 55.13% |

The independent exports add 1365 mapped occurrences, so do not contrast
this pooled recall with the 166-label two-project score. S4325 accounts
for 448/687 remaining misses. Additional locations are not automatically
false positives. Fixture changes informed development; do not use these
figures as out-of-sample accuracy estimates.

### M3j installed replay

Same four exports, pinned inventories, rule mapping and label multiplicity:
844 matched / 340 extra / 687 missed (71.28% relative precision, 55.13%
relative recall). S4325 remains 1/449. Module and member controls improve
supported syntax, not measured recall on this set. See the
[assertion inventory](../../MILESTONES.md#m3j1--unresolved-assertion-inventory).
Supplemental React hook contexts are outside that mapping: React Hook Form
lost 758 coordinates and gained four; Zustand lost two. These changes do
not establish a false-positive rate. The installed replay preserved native
findings, gate, hotspots and all 4309 graph edges relative to M3j.2.

### M3k.1 immutable guard replay

Using the M3j inventory and frozen Sonar coordinates, the installed CLI
matched 845, with 340 extra and 686 missed (71.31% relative precision,
55.19% relative recall). Only one supplemental coordinate changed:
Element Plus, packages/components/slot/src/only-child.tsx:41, S4325.
The destructured constant is truthy on fallthrough after an early return.
All native findings and 4309 graph edges were unchanged. Of 449 S4325
labels, two match. Outstanding postfix cases: 103 binding, 95 call and
64 member/expression. Do not assume DOM queries or callbacks always
produce non-null values, or infer loose mode from missing configuration.

### M3k.6 installed replay

M3k.1 and M3k.6 both match 845 of 1531 mapped Sonar occurrences across
the pinned Pinia, Zustand, React Hook Form and Element Plus exports.
340 extra, 686 missed, 71.31% relative precision and 55.19% relative
recall. The supplemental coordinate multisets, native fields and 4309
edges compared equal. S4325 still matches 2/449. In particular, knowing
a zero-argument function returns a literal does not prove that a DOM
query, external library call or deferred assignment cannot be null.
The new controls demonstrate behavior, not increased recall on these
exports. These are frozen reference labels, not fresh remote analyses.

### M3l.6 installed replay

Same four SHA-verified exports, mapped occurrences and scoring code.
Compare path, line and rule as multisets, not raw issue totals.

| Version | Matched | Extra | Missed | Relative precision | Relative recall |
|---|---:|---:|---:|---:|---:|
| M3k.6 | 845 | 340 | 686 | 71.31% | 55.19% |
| M3l.6 | 956 | 340 | 575 | 73.77% | 62.44% |

S6571 moved from 24/139 to 135/139, zero extras. All 111 new
supplemental observations were in Element Plus; the other three exports
were unchanged. No old observations removed. Exact native fields,
hotspots, gates and 4309 graph edges retained. No new runtime dependency,
rule mapping, or broader suppression. A maintenance finding is not a
confirmed bug. No S4325 improvement (2/449); the majority of the new
matches are the same idiom, not 111 independent semantic capabilities.
This is in-sample agreement, not an external estimate of accuracy.

### M3m.6 installed replay

Same four exports, frozen mapped path/line multisets. Both installed
builds retain 4309 base graph edges and all native findings, gate and
hotspot signals. Standard web analysis now checks one conservative
assignment shape discovered in the Oxc trial: immediately after a local
let initializer, each branch makes a single direct replacement without
an observed read. Do not remove possible initializer side effects.
Deduplicate against native coordinates after loading the syntax cache.

| Version | Matched | Extra | Missed | Relative precision | Relative recall |
|---|---:|---:|---:|---:|---:|
| M3l.6 | 956 | 340 | 575 | 73.77% | 62.44% |
| M3m.6 | 957 | 340 | 574 | 73.79% | 62.51% |

One additional match: Element Plus, table-v2 use-columns.ts:103.
No lost observations. Lab review rows are deliberately excluded; they
are not a second list to add to raw counts. No S4325 improvement.
The four sets contain no S1481 positives, so no recall claim for unused
locals. The six S1128 labels on Vue components cannot be assessed by
the JS/TS-only Oxc index. Other project shapes remain unverified.
