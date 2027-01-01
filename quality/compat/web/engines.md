# Offline engine evaluation | HU-SONDA-004

Evaluation only. No binaries, upstream rule code, target sources or tokens
distributed. macOS arm64. Reproduce with **plain** copies of the four
hash-verified exports in [the scorecard](scorecard.md), only .ts/.tsx
excluding .d.ts, no dependencies, config, VCS metadata, symlinks or plugins.
Use a separate tools directory and account for its licenses independently.
Do not invoke these tools on untrusted project configurations.

## Third-party candidates

| Component tested | Declared license | Reuse decision |
|---|---|---|
| [Oxc parser and semantic crates](https://github.com/oxc-project/oxc) 0.158.0 | MIT | Candidate for binding information, not a replacement type checker |
| [Oxlint](https://github.com/oxc-project/oxc) 1.100.0 | MIT | Standalone evaluation only |
| [tsgolint](https://github.com/oxc-project/tsgolint) 7.1.2000 npm wrapper | MIT | Not evidence of a single-license native distribution |
| [Biome](https://github.com/biomejs/biome) 2.6.12 | MIT OR Apache-2.0 | Isolated behavior comparison, no rule source copied |

Verified package metadata, not a transitive distribution clearance.
For MIT retain copyright and permission notices. If choosing Apache-2.0
retain license, applicable notices and indicate changed files. Review
embedded TypeScript, Go, target-specific binaries and transitive notices
before any redistribution. No license inference from a wrapper alone.
See [MIT](https://opensource.org/license/mit) and
[Apache-2.0](https://www.apache.org/licenses/LICENSE-2.0).

## Controls and invocation

Install exact versions outside the files being analyzed, scripts disabled.
Run each command from a fresh, disposable export. For Oxlint put both
binaries on PATH. Use a standalone config outside the export:

```json
{"plugins":["typescript"],"categories":{"correctness":"off"},"rules":{"typescript/no-unnecessary-type-assertion":"warn","typescript/no-redundant-type-constituents":"warn"}}
```

Generate a temporary tsconfig.json only in the Oxlint copy: target and module
ESNext, moduleResolution Bundler, types [], jsx preserve, noEmit true;
toggle strictNullChecks only. No ambient project tsconfigs. Run:

```sh
oxlint -c "$CONFIG" --type-aware -f json .
biome lint --only=nursery/noRedundantTypeConstituents --only=style/noNonNullAssertion --max-diagnostics=none --reporter=json .
```

A function returning x! from a required string parameter and another
from string|null distinguish the rules: strict Oxlint reports only the
former; Biome flags both. Both identify a concrete type intersected with
unknown. Never map a blanket style prohibition to S4325. See
[Oxlint typed backend](https://oxc.rs/docs/guide/usage/linter/type-aware.html),
[Biome assertion policy](https://biomejs.dev/linter/rules/no-non-null-assertion/)
and [constituents](https://biomejs.dev/linter/rules/no-redundant-type-constituents/).

## M3l.4 measurements

Three fresh processes per cell, median elapsed ms / max sampled process
tree RSS MiB (Darwin, 2 ms interval). Node shims and child processes
included. Brief peaks can be missed. No extrapolation to other machines.

| Export | Files | Biome | Oxlint strict | Oxlint loose | M3k.6 full CLI |
|---|---:|---:|---:|---:|---:|
| Pinia | 18 | 62.0/78.5 | 135.7/156.3 | 134.3/156.2 | 741.5/54.9 |
| Zustand | 31 | 61.8/83.3 | 135.9/169.6 | 138.3/168.7 | 1160.1/72.2 |
| React Hook Form | 289 | 94.9/119.7 | 208.6/298.9 | 220.5/308.7 | 3146.4/85.5 |
| Element Plus | 903 | 98.0/128.6 | 220.8/289.0 | 220.7/288.2 | 3209.6/83.1 |

Only two rules in each external command, versus complete native CLI with
fresh packs, scanning and reporting. The external time would represent
additional work, not an end-to-end replacement speedup. No Vue SFCs.

| Coordinate multiset | Matched | Extra | Missed |
|---|---:|---:|---:|
| S4325 M3k.6 | 2 | 0 | 447 |
| S4325 Oxlint strict | 211 | 155 | 238 |
| S4325 Oxlint loose | 448 | 296 | 1 |
| S6571 M3k.6 | 24 | 0 | 115 |
| S6571 Oxlint either | 139 | 399 | 0 |
| S6571 Biome | 138 | 0 | 1 |

Count using relative path and one-based diagnostic start line with
multiplicity. Same-line matches need not refer to the same expression.
Additional locations are not necessarily false positives. Biome's
noNonNullAssertion is a different policy and excluded from S4325.
Of 138 Biome S6571 candidates, 111 concern neutral unknown intersections;
use that observation to test an independent native rule, not to import
a second runtime. No new external binary on the default path.

## M3l.5 impact and admission order

Rank by consequence and proof quality before label volume. These are
M3k.6 counts, not confirmed defect or severity estimates.

| Priority | Evidence | Decision |
|---|---|---|
| Security invariant | Four native review locations in Element Plus, zero confirmed vulnerabilities reported across the four exports | Require exact hotspot and gate parity. No security ground truth in the mapped issue set; do not trade away review coverage for matches. |
| Reliability investigation | S6551: 18 misses, 0 matches. S1854: 15 misses, 5 extras | String conversions need object and coercion evidence. Assignment examples include compile-time type fixtures; require scope and read/write evidence before extending. |
| Admit to trial | S6571: 115 misses, 24 matches, zero extra | 111 missing coordinates involve neutral unknown intersections. Local type identity can be verified without an external checker. |
| Defer | S3735: 24 misses, all void calls | Native filter protects intentional promise consumption. Require a return-type proof before expansion. |
| Defer | S4325: 447 misses | 448 loose Oxlint matches come with 296 extras and peak memory over budget. Do not weaken null checks. |
| Precision first | S7721: 39 extras vs 14 misses; S6582: 41 vs 10; S4144: 39 vs 9 | Review additional coordinates before broadening. |

The 1260 labels outside the existing mapping do not enter these scores.
Do not change denominators to claim an improvement. Trial must preserve
all old matches, add no unmatched locations, keep the separate graph and
native results intact, and demonstrate acceptable installed CLI performance.
