# Product milestones | HU-SONDA-004

Start here after a context switch. This register separates the [original prototype contract](README.md#milestone-contract) from the five approved product workstreams. Local prototype status during M3; not a release declaration. M1–M5 are shorthand for the original backlog order, not new approvals.

## Product boundary

Build a small Rust CLI that developers and Codex can use offline. AI-first means deterministic Spanish Markdown for an external agent, not an embedded model or a mandatory API. Keep structured JSON private and the relationship graph separate. The on-demand pack model supersedes bundling all analyzers into one executable. Never equate file recognition with language support or a passing engine gate with complete analysis.

## First prototype: delivered slices, not full product acceptance

| Original commitment | Evidence | Limit |
| --- | --- | --- |
| Preserve history and isolate the fork | c26884e, upstream v0.4.1 | Work on the downstream branch. |
| Verified local engine, offline Markdown and private reports | 385b138 | Developer preview; see M1 and M2. |
| Separate relationship graph | 38aee2b | Optional SQLite snapshot and bounded queries, not a complete call graph. |
| Compare the same revision with Sonda and SonarQube | 226b121, 4012870 | Local authorized comparison; rule semantics and coverage are not interchangeable. |

## Original product backlog: what remains

| ID | Commitment and acceptance | Current evidence and gap |
| --- | --- | --- |
| M1 | Stable CLI, canonical JSON, lossless Markdown and distinct exit states. Check missing coverage, hostile text, large reports and no source writes. | Local v1 implemented: [schema](schema/result-v1.json), 7/7 issue round-trip, exit states, Unicode, hostile and large reports. Incremental parity remains an M3 gate. |
| M2 | Signed on-demand packs shared per OS user. Show source, size, license, destination and reuse before consent. Verify clean installation, tamper rejection, invalidation and offline reuse across two projects. | Local acceptance: [signed preview catalog and on-demand policies](README.md#m2-local-package-lifecycle), shared digest-verified core, tested offline across two projects. Production key management, rolling distribution and independent engine downloads remain outside the prototype. |
| M3 | C#/.NET 10 and web base first, then React and Vue. Verify C# 14, JS/TS, JSX/TSX, Vue script/template/style, HTML and CSS/SCSS with positive and negative cases. Compare cold, warm and one-edit runs, including full versus incremental parity. | Partial: web operators and profiles exist. [C# 14 probes](compat/csharp14/README.md) cover extension blocks and null-conditional assignment in the opt-in local fork (stock still warns); [Roslyn timing](compat/csharp14/README.md#local-decision-macos-arm64-10-cores) recorded; semantic, framework-specific coverage, markup/styles and end-to-end incremental validation remain open. A compiled rule cache is not an incremental scan cache. |
| M4 | Distribute per OS and architecture, verify on clean macOS, Windows and Linux hosts, prepare website delivery and Spanish instructions for developers and agents. | Partial: [M4 offline distribution](distribution/README.md), verified on the development Mac only. Clean host matrix pending. No hosting. |
| M5 | Later: preview redacted JSON locally; publish only a selected immutable analysis after explicit authenticated confirmation. Test authorization and rejection with mocks. | Deferred. No background sync, automatic upload, graph upload or cloud deployment. |

**Graph extension (approved alongside M1–M3):** keep only status and a query pointer in Markdown. Preserve cycle-safe exploration in both directions. Verify stale and deleted inputs, ambiguous links, interruption, memory, storage, timing and unchanged findings before considering default indexing. Keep it opt-in meanwhile.

## Supporting work, not substitute milestones

- HU-SONDA-005/006: detector comparison, performance trials, issue remediation and manual security reviews (4012870 through 4ac3383).
- HU-SONDA-007: local review ledger and evidence-based fix checks (88cadb3, 0200814, ecd855b).
- HU-SONDA-008/009: hybrid compiled catalogs and web operators (7e79072 through 85ca355). Direct nested calls only for data flow. The expanded example policy is opt-in.

## Current delivery
- M3 compatibility tests (69ea112): Roslyn accepted all four inputs. Two stock parser warnings remain incomplete, not green. M3a (7b89e94) upgrades both grammars to 0.25.1, adapts AST consumers, invalidates previous cache entries and keeps invalid syntax incomplete.
- M1 (9d1c5da): seven synthetic findings, separate engine and local verdicts, 0 open issues in the same-revision dual scan.
- M2 local preview: signed metadata and separate policy activation, not a new remote service. Recheck both analyzers on this revision.

## M3b performance decision

Roslyn won the warm syntax-only comparison. No Roslyn runtime is shipped. The 200-file CLI medians changed by +0.76% (compatible subset) and −0.31% (mixed C# 14). Do not infer semantic compatibility or incremental parity. The isolated native parser slowed down on the compatible subset; track this separately from total scan time.

## M3c optional Roslyn evaluation

[Offline prototype and evidence](compat/csharp14/README.md#m3c-optional-semantic-worker-experiment). Fresh sidecar missed the 3% end-to-end budget on all three corpora (+4.07% to +6.57%); concurrent reuse met it (+0.17% to +0.32%) but peak RSS reached 926.84 MiB in one 500-request stress run. Keep the native default. No production daemon or SDK dependency. Diagnostics were isolated from the native gate; full project semantics remain unverified.

## M3d.1 bounded Roslyn sessions

[Memory and recycling checks](compat/csharp14/README.md#m3d1-bounded-optional-session) passed on the M3c fixtures. Child-only 96 MiB managed heap, retirement at 208 MiB sampled RSS or 512 requests. Measured peak 162.16 MiB over 1,537 requests and three retirements; median CLI change −1.70% to +1.72% with accelerated recycling. Small fixture p95 increased; no hard memory guarantee or always-on service. Native CLI remains unchanged.

## M3d.2 multi-project .NET 10 analysis

[Offline semantic prototype](compat/csharp14/README.md#m3d2-multi-project-net-10-semantic-experiment) validated on four SDK libraries: separate Roslyn assemblies, constructor injection, registration and cross-assembly accessibility. SDK agreement on clean input, CS0311, CS1061 and CS0122. Peak worker RSS 154.97 MiB in the endurance test, concurrent median +0.12% / +1.42% for 4 / 200 files. Only the documented synthetic project subset is supported. No package resolution, general MSBuild evaluation or production integration.

## M3d.3a semantic relationships

[Optional semantic graph](compat/csharp14/README.md#m3d3a-optional-semantic-graph). On the M3d.2 fixture, 13 evidence-backed edges cover assembly references, interfaces, constructors, declared methods, calls and registrations. The private graph and bounded Markdown queries remain separate from the native gate and SQLite index. No automatic installation or inferred runtime dispatch. The graph-only adapter missed the 3% wall budget; keep experimental.

## M3d.3b diagnostic reconciliation

[Optional consolidated report](compat/csharp14/README.md#m3d3b-diagnostic-reconciliation). Three verified cross-engine mappings, exact coordinates, two-source evidence and conservative ambiguity handling. Eight reports become four findings in the Unicode control. Native gate unchanged. Latest session medians met +3% (20/24 semantic reuses); uncached worker peak 175.27 MiB. Startup, realistic solutions and broader mapping coverage remain open.

## Resume and close a milestone

1. Read this register and the [CLI guide](README.md). Check the branch, working tree and latest verification before relying on historical results. Next: M3. Keep native syntax; Recheck uncached latency, memory and diagnostic mappings on realistic project structures before integration. Keep semantic reports opt-in. For language work, resume M3 at C#/.NET 10 and web gaps. No change of priority is implied by an investigation.
2. Map each new task to a milestone or label it supporting work. Record what changed, remaining gaps, evidence and the next open criterion here. Do not mark a milestone complete from a single fixture.
3. For code milestones, run tests, compare both analyzers on the same revision and scope, verify overall issues and review status, and report incomplete coverage separately. Compare medians against the previous release (3% full CLI budget; 5% detector at equivalent scope). Push each tested milestone and verify the remote revision.
4. Keep credentials, private evidence and source uploads outside the fork. No corporate connections, paid services, deployment or changes to existing services without separate authorization.

### HU-SONDA-004 / M3d.4a — overlap cold startup

12 rotating fresh runs per fixture on the evaluation Mac, elapsed median / max ms:

| C# files | 7ab6ff2 | launcher | native only | isolated worker peak MiB |
|---|---|---|---|---|
|4|459 / 591|436 / 524|378 / 501|120.2|
|200|533 / 574|503 / 565|437 / 483|127.3|

Same graph and diagnostics excluding run IDs, same expected incomplete gate (3).
Faster than the previous adapter; **not** within 3% of native-only cold latency.
RSS is for Roslyn, not all concurrent processes. Next: dependency-aware sessions.

### HU-SONDA-004 / M3d.4b — [project graph sessions](compat/csharp14/README.md#m3d4b--local-session)

Local opt-in, synthetic SDK project subset only. Content fingerprints and the
ProjectReference DAG bound parsing and rebinding. 1,539 genuine edits per mode,
200 files, 4 sequential workers per mode, 513 observations per row (ms):

| Edited project | Rebound | Full median / p95 | Incremental median / p95 |
|---|---:|---:|---:|
| Composition | 1 | 28.74 / 34.10 | 17.62 / 20.82 |
| Infrastructure | 2 | 28.48 / 33.80 | 20.67 / 24.49 |
| Domain | 4 | 28.44 / 33.50 | 26.36 / 30.57 |

Isolated Roslyn peak 173.83 MiB incremental vs 180.69 full, below 256 MiB
on this fixture, not a hard OS cap. Native scan remains full. With native
reports, 15 paired passes: median 444.32 → 437.98 ms but maximum 486.79 →
532.09 ms. Identical native fields, semantic graph and consolidated diagnostics
except run IDs. Check additions/deletions, same-size/mtime edits, topology,
inaccessible members, invalid DI, cycle rejection and recycling with
`check_incremental.py`. SonarScanner CLI does not analyze C#; use a separate
.NET scanner integration before claiming C# Sonar coverage.

Final cold retest vs 7ab6ff2 (12 rotating runs): median 446.68 → 429.52 ms
(4 files), 513.70 → 485.97 ms (200). Maxima 466.60 → 452.43 and 554.15 →
509.05 ms. Still slower than native-only (359.13 and 430.40 ms). Remaining:
realistic solutions, native full-scan cost and lower adapter startup overhead;
no default rollout.

Extended wall retest (60 alternating pairs on the same 200-file fixture,
one edit per pair rotating the three projects; inventory, native gate and
both JSON outputs compared): full vs incremental median 423.86 → 419.54 ms,
nearest-rank p95 496.91 → 450.55 ms, max 787.02 → 670.61 ms. No mismatches.
The 1% median difference is too small to infer a general CLI speedup.

### HU-SONDA-004 / M3d.5a — mixed Sonar review

[Scanner for .NET](compat/csharp14/README.md#m3d5a--local-mixed-sonar-review)
replaces the language-blind CLI invocation for local dual validation.
Explicitly include mixed sources and compile the three C# files from HEAD.
Keep runtime packaging separate. Check the gate and language inventory on
every revision; analyzer execution does not imply C# test coverage.

### HU-SONDA-004 / M3d.5b — [native file reuse](README.md#opt-in-native-incremental-analysis)

M3d.5a at 1a95932: mixed scan imported Roslyn (310 C# NCLOC across three
files) alongside Rust, Python and web; S2638 fixed, both gates clean.
The comparison script now calls the mixed workflow and requires coverage
inputs. No C# test coverage inferred.

Use the engine's existing file-fact cache, keyed additionally by trusted
project/catalog, not a second parser cache. Recompute global passes.
`check_native.py` uses QUALITY_BIN and SONDA_BIN (M3 build), checking
reuse, mutations, move, deletion and hotspot add/remove. Corrected the older
same-length semantic test: GetCost was one character shorter than GetPrice.

Mac arm64, synthetic .NET 10, one source edit per pair. Native: after one
initial pair, alternate order for 20 pairs; all other token entries retained.
Integrated: 20 pairs including first use, rotate three projects. Times in ms.

| Scope | Full median / p95 | Incremental median / p95 |
|---|---:|---:|
| Rust CLI, 4 files | 351.93 / 493.84 | 343.42 / 407.42 |
| Rust CLI, 200 files | 411.29 / 417.18 | 368.53 / 371.63 |
| CLI with Roslyn session, 200 files | 417.91 / 422.54 | 368.68 / 374.16 |

No report/gate mismatch in measured pairs. Initial cache population can cost
more (200 files: 448.79 → 469.96 native, 455.36 → 490.64 integrated).
Sampled warm session tree RSS reached 166.1 MiB, not a guaranteed ceiling.
Keep opt-in. Remaining: reduce cold latency and test larger trusted solutions,
cache lifecycle across projects, and Windows/Linux before default rollout.

### HU-SONDA-004 / M3d.6a — [bounded native sessions](README.md#bounded-native-sessions-m3d6a)

The initial many-file cache regressed on short synthetic records; replace it
only in temporary sessions with a single-generation packed snapshot. Buffer
report I/O. Keep parser isolation and recheck hashes, global passes and gates.
Run `python3 compat/csharp14/roslyn/scale.py` with matching QUALITY_BIN and
SONDA_BIN. Mac arm64, four synthetic SDK projects, three alternating pairs
per rate (median full → session ms). 30 pairs including first use, identical
inventory, issues, warnings, hotspots and gate. Expected incomplete exit 3
(missing coverage). Short record files do not model arbitrary project sizes.

| Files | 1% edited | 5% edited | 20% edited |
|---|---|---|---|
|1,000|407 → 394|405 → 398|408 → 398|
|5,000|541 → 444|549 → 449|547 → 467|
|10,000|746 → 538|725 → 544|721 → 580|

First requests (one sample each) 410 → 752, 564 → 603 and 782 → 824 ms:
cold guard not met. Keep opt-in. M3d.5 Roslyn failed at 10k under the 96 MiB
managed heap; native results alone are not semantic acceptance.

### HU-SONDA-004 / M3d.6b — bounded native and .NET preview

Two isolated native workers instead of five. Repeat scale.py with --bounded
on the session command only. Thirty pairs matched. Median full → bounded
session ms, three edits per cell:

| Files | 1% | 5% | 20% |
|---|---|---|---|
|1,000|405 → 343|405 → 343|427 → 353|
|5,000|557 → 408|544 → 425|552 → 472|
|10,000|709 → 494|735 → 526|734 → 618|

Cold session vs full still regressed: 745 vs 407, 742 vs 566, 1126 vs
712 ms respectively. This is an opt-in repeated-edit optimization.

[Bounded integrated one-shot](compat/csharp14/README.md#m3d6b--bounded-one-shot):
12 matched pairs including empty native cache. Wall ms (bounded full →
bounded native reuse; both run complete Roslyn), one sample per condition.
Peak sampled aggregate RSS across these requests, not just the .NET worker:

| Files | 1% | 5% | 20% | Peak MiB |
|---|---|---|---|---|
|1,000|860 → 794|888 → 852|863 → 825|193.7|
|5,000|1712 → 1466|1761 → 1494|1747 → 1631|233.9|
|10,000|2938 → 2401|2974 → 2477|2994 → 2689|252.6|

All 10k runs completed here; 3.4 MiB sampled headroom is narrow. Summed RSS
may double-count shared pages or miss brief peaks. Serial isolation trades
parallel speed for memory. Unbounded parallel remains outside the target.
At M3d.6 this remained opt-in. Next: cold sandbox startup, more representative
source sizes and longer sustained measurements before rollout.

### HU-SONDA-004 / M3d.7a — [Rust supervisor](compat/csharp14/README.md#m3d7a--rust-supervisor)

Port the trusted solution scan and bounded graph queries into the native
CLI. Keep the M3d.6 worker, compiler diagnostics, exact reconciliation keys,
source checks, native hotspots, gate and immutable reports. Rust replaces
Python for execution, not the .NET runtime or the test oracle. Compare
Unicode, API breaks, visibility, invalid DI and stale graphs before promotion.

### HU-SONDA-004 / M3d.7b — [standard optimized scan](README.md#standard-optimized-analysis-m3d7)

M3d.7a (d37f845b): Sonda and SonarQube passed with zero issues. M3d.7b
promotes the Rust supervisor for compatible solutions without flags; no
Python interpreter at runtime. Standard scan uses a persistent private
packed cache. Session uses a temporary one. Both run all applicable checks,
not a sampling profile. Hash the exact manifest bytes parsed and reuse the
source inventory within each pass, **not** across the final freshness check.
Unsupported C# cannot receive a clean native-only result.

Cold process and empty scanner cache, alternating pairs on macOS arm64.
Compare M3d.6 Python bounded incremental with plain Rust scan, same engine
and .NET worker sources. OS page cache not cleared. Medians:

| Synthetic C# files | Pairs | Wall ms before → after | Tree RSS MiB before → after |
|---:|---:|---:|---:|
|4|5|966 → 922|187.5 → 166.4|
|1,000|5|1212 → 1124|194.5 → 170.3|
|5,000|3|2208 → 1939|234.7 → 208.2|
|10,000|3|3615 → 3153|252.9 → 233.1|

All 16 pairs matched files, native gate, warnings, issues, hotspots,
diagnostics and graph excluding run IDs; exit 3 (missing coverage), not a
green gate. Sampled tree maximum 233.2 MiB, not a hard bound. Six separate
parity cases include source edits, Unicode and deletion. Four query modes
matched. No claim of parity for arbitrary repositories or MSBuild.

Next validation: representative larger source bodies, sustained edits,
realistic project layouts and repeatable cold-start regression checks
before broader distribution. No change to M4/M5 scope.

### HU-SONDA-004 / M3d.8 — [nested .NET sources and regression checks](compat/csharp14/README.md#m3d8--nested-source-regression-checks)

Standard scan only. Keep exact project-relative locations, reject obsolete
workers and unknown diagnostic paths. Overlap signed native pack verification
and source preparation with trusted worker startup, not the two analysis
processes. Disable dynamic PGO for the short-lived worker. No rule changes.

macOS arm64 synthetic .NET 10, three alternating cold pairs and six edit
pairs per size, same native pack. Each extra class calls a pricing dependency
and branches on discounts and delivery. Wall medians in ms vs 763883d2:

| Files | Cold before → after | Edit before → after | Candidate peak MiB |
|---:|---:|---:|---:|
|260|1178 → 1143|733 → 708|171.91|
|1,004|1832 → 1773|1057 → 1035|183.09|

18 paired results matched. Six further fresh-vs-cache pairs on nested code
with async checkout, DI and 64 same-named files covered breaking edits,
deletion, restoration and repair. Offline SDK confirmed clean and CS1061.
All scanner comparisons intentionally lacked coverage (exit 3). Short runs
and sampled tree RSS cannot establish a universal SLA or a hard memory cap.
First iterations missed cold medians; retain both speed and quality guards.
Next: sustained larger applications and SDK input fidelity. Keep M3 web
and M4/M5 acceptance separate; no corporate checkout or rollout implied.

### HU-SONDA-004 / M3d.9 — [real solution compatibility](compat/csharp14/README.md#m3d9--classic-solutions-and-mixed-workspaces)

Standard scan now recognizes classic Visual Studio solutions and virtual
XML folders, dotted names, src/tests project layouts and cross-folder
references. The synthetic classic and XML variants produced the same 22
edges. A breaking edit mapped to the correct solution-relative file.
Traversal, duplicate entries and ambiguous projects cannot enter Roslyn.

Unsupported solution layouts keep the native scan and explicitly report
incomplete semantics with a separate private inventory. The strict request
still errors. No restore, build, project scripts or publication. Per-file
cache for partial layouts avoids retaining two packed generations; a
synthetic edit and repair restored the original findings and gate. More
disk entries are a deliberate trade-off, not a different rule profile.

Real-workspace validation is recorded outside the fork. No source, local
paths, private project identifiers or findings belong in this repository.
Open: resolve target-specific reference packs and approved offline dependency
assets, model shared build inputs, and validate complete ASP.NET/EF and
test-project semantics. Do not count native-only results as semantic parity
or a guaranteed memory ceiling. M3 web and M4/M5 remain separate.

### HU-SONDA-004 / M3d.10a — cold C# member analysis

Profile-driven change: index qualified member uses and property writes
lazily per class. Retain outer-scope lookup, declaration shadowing,
overload checks, word boundaries, ordering, the two-worker sandbox and
the existing cache policy. The index borrows one file only. No shortcut
for a warm cache, no rule removed. Rebuild both engine and signed local
catalog with the existing [preview recipe](compat/csharp14/README.md).
Compare cold and unchanged scans on the same private tree; require
identical findings, metrics, inventory, native gate and original skip
warnings. Private results stay outside the fork. This optimization does
not resolve missing compiler inputs or imply complete .NET semantics.

### M3d.10b — local compiler input evidence (M3d.9 remains open)

The fallback inventory now distinguishes visible assets, literal cache
matches and unclassified declarations per project. See the [CLI
guide](README.md#offline-net-input-checks). No build, restore, package
execution or semantic success is inferred. Closing this milestone still
requires verified target-specific references, generated and linked
sources, complete diagnostics and graph parity within the scanner budget.

Three further standard cold/repeat pairs with a populated isolated
package cache: 11,877/217 ms median, 248.41/156.30 MiB maximum sampled
process-tree RSS. All six retained native parity and explicitly reported
incomplete analysis. These are local observations, not hard limits;
dependency preparation and separate compiler experiments are excluded.

### HU-SONDA-004 / M3d.11 — Roslyn residency (partial)

Stream trusted PE metadata, release redundant large-project source text
and share graph collection at tree granularity. No rule or diagnostic
category was disabled. See [regression instructions](compat/csharp14/README.md#resident-compiler-inputs-m3d11).
A separate offline experiment visited every source in a mixed-target
fixture using reconstructed inputs, metadata-only dependency outputs and
bounded batches. This is not build equivalence: evaluated source sets,
generators, assembly-level findings, graph edges across metadata and
end-to-end RSS/time remain acceptance checks. The 256-case synthetic
edit median increased from 685.47 to 691.63 ms despite full artifact
parity. Do not close M3d.9 or promote the experiment to default.
At 512 cases cold rose from 1358.55 to 1372.44 ms; edits measured
822.64 vs 822.44 ms. Peak sampled candidate RSS was 174.56 MiB.
Both sizes passed parity but missed one strict timing check each.

### HU-SONDA-004 / M3d.12 — integrated Rust snapshot execution (partial)

Standard scan now automatically supervises an offline Roslyn pass for
an otherwise unsupported solution **only** with an operator-provisioned
input snapshot. Native analysis and semantic batches run serially; every
batch binds against the entire pinned project. Results are local, separate
from native findings, and the scan remains incomplete. Exact-input cache
reuse is not edit-aware recompilation. [Provisioning and failure modes](compat/csharp14/README.md#reconstructed-solution-snapshots-m3d12-local-preview).

Release acceptance still requires an evaluated compiler export, generator
and assembly diagnostics, cross-assembly graph parity, safe invalidation
after edits and repeatable full-process performance. No private fixture,
resolved package, source path or snapshot is distributed in this fork.

One release trial after digest optimization: cold 32.589 s / 253.42 MiB,
repeat 350 ms / 155.44 MiB. All native fields under comparison and every
reconstructed diagnostic and graph record matched the earlier separate
runs. Sampled RSS, not a hard cap. The prior native-only warm run was
250 ms; it did not check the extra compiler inputs or produce this graph.

### HU-SONDA-004 / M3d.13 — automatic project graph invalidation (preview)

In a trusted mixed-target snapshot, standard scan accepts edits to
existing in-root C# items, rebuilds all owners and downstream projects,
and refreshes reference metadata before rebinding consumers. Reuse is
content-addressed; revert can reuse the prior verified generation. The
graph comes from pinned compiler references checked against declared
project edges, not incomplete invocation edges. A legacy snapshot with
no output map remains immutable. See [operator instructions](compat/csharp14/README.md#project-graph-invalidation-m3d13).

Isolated warning probes (incremental vs fresh, one pair each): one leaf
1.836 vs 31.894 s, producer and one consumer 6.753 vs 33.019 s, shared
producer and nine dependents 21.969 vs 33.824 s. Ordered diagnostics,
edges and compared native fields matched. Each run stayed below 256 MiB
sampled process-tree RSS, not a hard cap. A synthetic signature change
exercised transitive rebinding and a previously valid call becoming
invalid. Structural edits and generator refresh still require a new
export. Full evaluated build equivalence and M3d.9 remain open.

An additional method-body probe introduced one unresolved call and three
graph entries. Incremental 1.452 s / 187.94 MiB matched fresh 32.118 s /
252.34 MiB record for record, and restoration removed the new findings.

### HU-SONDA-004 / M3d.14 — project discovery and file membership

Standard scans of graph-enabled snapshots now record project changes
and reconcile additions, deletions and renames of unambiguous SDK C#
sources. Cache identity includes membership. Configuration drift requires
a new trusted export and publishes native-only evidence. See the
[operator guide](compat/csharp14/README.md#automatic-inventory-changes-m3d14).

On an isolated mixed-target fixture, add / rename / remove took 1.410 /
1.518 / 1.058 s versus 33.705 / 33.877 / 34.405 s for separately updated
inventories with fresh caches. Ordered graph and diagnostic records and
compared native fields matched. Maximum observed tree RSS across these
pairs was 253.88 MiB, not a hard cap. Project addition, renaming, removal
and solution removal requested a refresh; restoring the original structure
restored reuse. Evaluated compiler inputs, generators and full build
equivalence are still open; do not close M3d.9.

### HU-SONDA-004 / M3d.15 — bounded verification and new libraries

[Standard scans](compat/csharp14/README.md#new-offline-libraries-m3d15)
can add independent SDK net10.0 libraries using already pinned framework
references. Fixed inputs are still hashed, with up to three workers.
A twelfth project with an unresolved call rebuilt alone in 993 ms /
155.66 MiB versus 34204 ms / 253.42 MiB with an explicit fresh inventory.
Ordered diagnostics, graph and compared native fields matched. Repair,
nullable changes, reuse, unsupported package fallback and removal passed.

Unchanged mixed-target median: 365 -> 352 ms (seven alternating pairs).
Strict timing remains open: synthetic 256 edits +2.73 ms and 512 cold
+14.97 ms; 256 cold and 512 edits improved. Neither sampled RSS nor
these timings guarantee a cap. M3d.9 remains open: evaluated solution
changes, implicit usings, dependencies and generators need trusted inputs.

### HU-SONDA-004 / M3d.16 — bounded offline reference resolution

[Offline binding](compat/csharp14/README.md#offline-reference-binding-m3d16)
connects new simple net10.0 libraries to each other, including transitive
compile assets from pinned NuGet restore evidence. Producer API changes
rebind consumers. Missing versions, ambiguous links and cycles require
refresh. No restore, execution of targets or fallback to stale metadata.

On an isolated 11-project export, two additions with a transitive package
took 1886 ms / 209.05 MiB versus 34145 ms / 253.64 MiB fresh. Independent
synthetic reference emission and explicit inputs matched graph, diagnostics
and compared native fields. Unchanged median 349 -> 344 ms. Strict timing
still open: 256 edits +0.08 ms and 512 cold +7.90 ms. Sampled peaks are
not a hard cap. M3d.9 remains open for evaluated mixed-target links,
generated inputs, unsupported packages and full build parity.

### HU-SONDA-004 / M3d.17 — target-aware project edges

[Mixed-target binding](compat/csharp14/README.md#mixed-net-8-and-10-references-m3d17)
reconstructed all 11 intentionally omitted edges from a pinned export,
including four net10.0 consumers' links to net8.0 producers. Ordered
diagnostics and graph matched; breaking a probe on an existing edge
recomputed only the two affected projects and surfaced CS0117.

Two new mixed-target libraries: 1485 ms / 203.97 MiB vs explicit fresh
34396 ms / 253.98 MiB with matching compared outputs. Reverse binding
was rejected. Unchanged median 366 -> 354 ms. Synthetic 256 edits
720.195 -> 730.125 ms missed strict timing despite improvements on
the other medians. Sampled memory is not a hard cap. M3d.9 remains open
for evaluated inputs, arbitrary structural changes and generated code.

### HU-SONDA-004 / M3d.18 — automatic checkout recognition

[Standard solution scans](compat/csharp14/README.md#automatic-workspace-selection-m3d18)
can recognize a new checkout by exact tracked content against one prior
trusted local graph. They revalidate inputs, record a private binding and
report provenance. Simple SDK libraries also support standard implicit
usings and compatible existing restore assets without a prior profile.

An unregistered mixed-target checkout matched all 1147 warnings and
16231 relations with the migrated catalog. An empty catalog on that same
checkout (no local restore assets) produced native findings only. This is
not general cold-machine bootstrap. New source probe rebuilt one project
in 1543 ms / 188.39 MiB. Unchanged median improved from 351 to 320 ms
after overlapping verification. Synthetic timing was mixed; retain
strict performance and M3d.9 as open until cold bootstrap, generator
coverage and evaluated build parity are established. RSS is sampled.

### HU-SONDA-004 / M3d.19 — profile-free mixed solutions

[Offline bootstrap](compat/csharp14/README.md#offline-bootstrap-m3d19)
reconstructs the supported graph without a previous scanner profile, build
outputs or restored assets. It still requires trusted installed tooling
and a populated package cache. Clean trial: 11 projects, 849 trees including
two generated sources, zero compiler errors, 1147 ordered warnings and
16231 ordered edges matched after normalizing one generated filename.
39951 ms / 251.20 MiB sampled vs 34771 ms / 253.12 MiB with a prior
profile. Cold speed, a hard memory ceiling and full evaluated parity
remain open. This does not close M3d.9 or change the partial gate.

Installed verification at e32e5fa7: 37411 ms / 251.33 MiB cold, 319 ms /
156.94 MiB unchanged. Seven alternating unchanged pairs: median 309 ms
with the previous profile vs 317 ms without. Native fields matched. The
synthetic 256 cold and 512 edit medians regressed by 7.83 and 5.58 ms;
the other two improved. Both strict speed checks therefore remain open.
Both self-scanners reported zero issues after refactoring. Next: profile
restore, generation and reference emission separately; accept only with
unchanged diagnostics, edges, native results and the same memory budget.

### HU-SONDA-004 / M3d.20 — bounded cold-start reuse

[The default scanner](compat/csharp14/README.md#bounded-cold-start-reuse-m3d20)
now reuses the Roslyn process for consecutive small requests but creates
independent compilations, streams and reference handles. Older worker
receipts remain compatible. No concurrency increase or skipped work.
A profiled fresh scan reduced observed launches from 22 to 13 and
elapsed time from 39.809 to 34.602 s, with 250.66 MiB sampled process-tree
RSS. Native fields and both ordered streams matched the M3d.19 baseline
without normalization. This is not a hard memory or latency guarantee;
evaluated build equivalence and M3d.9 remain open.

**Acceptance: partial.** Three further fresh scanner homes took 36.116,
35.752 and 35.867 s (median 35.867 s; max sampled 251.48 MiB). Warm
median 317 ms. Installed launcher: 36.494 s / 251.95 MiB cold. Compared
to the profiled M3d.19 control, the installed run saved 3.315 s, but the
strict <35 s target is not repeatable. Both self-scanners reported zero
issues on bb576e65. Do not raise concurrency or trim diagnostics to pass.
Next: isolate native sandbox and large compilation costs under matched
conditions and require repeated sub-35 s runs with exact stream parity.

### HU-SONDA-004 / M3d.21 — native C# cold scans

[File-local reuse](compat/csharp14/README.md#native-c-cold-scans-m3d21)
keeps graph construction, type resolution and syntax walks reusable across
rules without sharing rule decisions. No reduced scan profile, extra
workers or preloaded analysis. Native standalone 11.68 -> 9.86 s with
identical decoded reports. Three consecutive fresh scanner homes: 32.659,
33.075 and 32.617 s; aggregate sampled peaks 252.06, 251.59 and 251.94 MiB.
The 32.659 s median compares with 35.867 s in M3d.20. Five warm runs:
311 ms median. Compared native fields and both ordered evidence streams
matched in every cold run. This is a local measurement, not a hard memory
limit or a guarantee for other inputs. The reconstructed graph remains
partial and M3d.9 is not closed by a performance result.

### HU-SONDA-004 / M3d.22 — compact native platform catalog (partial)

[Compact platform declarations](compat/csharp14/README.md#compact-platform-declarations-m3d22)
avoid spare capacity in the immutable .NET 8 catalog of each sandbox.
Three fresh homes: 31.970, 32.015, 32.224 s. Before offline restore:
227.14, 230.16, 222.05 MiB; end-to-end sampled peaks: 251.92, 252.56,
251.25 MiB. Five unchanged scans: 327–357 ms, median 333 ms.
Native fields matched and both ordered streams were byte-identical to
M3d.21. The aggregate 230 MiB goal is **open**. Lower managed heap
limits broke Roslyn batches; no such settings shipped.

The offline audit reconciled all 11 declared project edges, 3 emitted
reference digests, 877 distinct external assembly input hashes and 836
repository C# paths. No missing declared project edge was demonstrated.
This is not evaluated build evidence; M3d.9 remains open. Next: profile
Roslyn live memory during the largest batches and metadata emission;
compare against trusted build inputs when available.

### HU-SONDA-004 / M3d.23 — Roslyn reference residency

[Worker change and regression](compat/csharp14/README.md#roslyn-reference-residency-m3d23):
keep lazy assembly reads without duplicate stream buffering. A warm cache
must reject altered reference bytes. Keep fixed ordered batches: a
byte-weighted split saved less than 1 MiB in the probe relative to
unbuffered fixed batches and showed no speed benefit. Metadata emission
still processes the complete compilation. Prefetch crossed the test stop.

Fresh homes: 32.179, 32.845, 32.534 s, peaks 252.73, 251.78, 251.77 MiB.
Unchanged: 330–448 ms, median 342 ms. Exact native and ordered stream
parity with M3d.22. No material end-to-end memory improvement; peaks
also occurred before offline restore. Keep **256 MiB** as the measured
fixture budget, **230 MiB** as a non-blocking stretch goal. No claim of
MSBuild equivalence or closure of M3d.9. Next M3 focus: web baseline
(JS/TS, JSX/TSX, HTML and styles), then React and Vue positive/negative
controls and graph checks. Keep the .NET regression suite in place.

### HU-SONDA-004 / M3e.1 — web baseline

Verified native debugger and self-comparison controls on JS/TS/JSX/TSX;
added [supplementary web checks](README.md#web-checks-m3e) for HTML,
CSS and SCSS, previously absent from native inventory. Includes negative
controls and isolation checks. Limited lexical coverage, not full parsers.

### HU-SONDA-004 / M3e.2 — React

[React checks](README.md#react-observations-m3e2) with paired TSX controls.
Explicit pack only. Local syntax evidence, not framework runtime analysis.

### HU-SONDA-004 / M3e.3 — Vue

[Vue controls](README.md#vue-observations-m3e3) exercise setup macros,
Options API, templates and scoped styles. Synthetic SFC coverage only.

### HU-SONDA-004 / M3e.4 — cross-stack graph

[Literal HTTP links](README.md#browser-to-api-edges-m3e4) in the opt-in
SQLite artifact. Negative controls cover ambiguity, computed methods,
nonlocal base URLs and route parameters. No automatic upload.

### HU-SONDA-004 / M3e.5 — incremental web and application comparison

[Incremental web controls](README.md#incremental-web-scans-m3e5). Median
CLI wall times in ms over three fresh source copies, including graph,
both web overlays enabled. Reused supplemental files after one edit:

| Local source | Cold | Warm | Edit | Full edited | Reuse |
|---|---:|---:|---:|---:|---:|
| Fork web/src | 1261.9 | 112.7 | 426.5 | 1643.2 | 73/74 |
| Pinia playground/src (2c2bb54f) | 342.1 | 37.8 | 313.1 | 713.0 | 31/32 |

Native fields, supplemental results and SQLite edge rows matched.
Previous fork comparison ab62c679: zero issues for both default native
Sonda and SonarQube on the mixed export. The explicit React policy
separately generated 210 JSX handler findings from one rule. They are
not 210 confirmed bugs or evidence of higher recall. Public Pinia was
local CLI only, not sent to SonarQube: 45 native issues with Vue policy
plus one missing-key observation confirmed at views/404.vue:5.
Next: calibrate React handler noise and collect labeled examples for
framework semantics; preserve M3d.9 and distribution as separate work.

### M3f.1 — advisory calibration
Group major React inline-handler smells in Markdown, retaining all locations,
IDs, raw issues and native gate. Do not treat a style warning as a proven bug.
Exclude longer Vue pseudo-identifiers from the legacy selector match.

### M3f.2 — local TypeScript semantics
Web checks explicit primitive declarations against literal initializers.
React and TS share one parse; cache identities distinguish pack selection.
Not a project type checker: no inference, aliases, unions or imports.

### M3f.3 — static service and DTO links
Graph adds uses_service for resolved service-named imports in files with
a resolved component use, and uses_dto for simple unique local *Dto
signature types on HTTP actions and literal minimal endpoints. Uses the
existing parse. No runtime call claims, namespace binding or dynamic URLs.

### M3f.4 — real UI replay
Frozen Sonar coordinates on three revisions of the same fork UI, not
three independent applications. Local scan, no re-upload of old revisions.

| Revision | Sonar issues / lines | Default issues / shared lines | React issues / shared lines |
|---|---:|---:|---:|
| ae2bb6cf | 114 / 106 | 51 / 9 | 270 / 21 |
| 9278154a | 38 / 35 | 31 / 3 | 249 / 14 |
| ffa257c4 | 28 / 25 | 19 / 3 | 238 / 12 |

Shared lines are not rule equivalence. First revision: 56 S4325 findings
alone; literal type checks do not detect redundant type assertions.
Pinia remains Sonda-only. A second independent paired application is open.

### M3f.5 — bounded parallel web graph collection
Two partitions for web-only graphs with >=128 files, each <=256 KiB,
when multiple CPUs are available. Serial fallback, deterministic merge.
Mac arm64 release, three runs each, medians in ms vs d299ee9d:

| Fixture | Cold | Warm | Edit | Fresh edited | Peak sampled RSS incl. harness |
|---|---:|---:|---:|---:|---:|
| Serial | 5663.0 | 1051.6 | 1331.9 | 5954.1 | 157.06 MiB |
| Two partitions | 5520.4 | 879.7 | 1117.1 | 5821.8 | 158.08 MiB |

Eight copies of web/src plus root main.tsx, React + Vue + graph:
585 native files, 593 web, 592 reused after edit. Same-path stable
cross-build parity including 1680 issues, 32 hotspots and 624 edges.
Synthetic scale proxy, not an independent app, peak guarantee or SLA.

### M4 — offline distribution preview (partial)
Same-host packaging, external checksums, signed engine plan, host detection,
explicit consent, new destination only. Planning must not create a home.
Mac arm64 real install, cancellation, tamper, overwrite and scan checks.
Linux and Windows require native builds, signed matching engines and
clean-host sandbox verification. Not a production signature or website.

### M3g.1 — locally proven TypeScript assertions
Web pack: report redundant primitive assertions on direct typed parameter
returns and repeated primitive casts, not arbitrary non-null operators.
Do not assume a TypeScript version, compiler defaults or missing strictness.
The archived 56 S4325 findings are a comparison set, not a pass target.

### M3g.2 — relink typed constants
Cache per-file syntax facts and re-resolve named relative imports, including
aliases, against the current native inventory. Handle top-level initializers
using explicitly typed exported primitive constants with matching literals.
No package, barrel, path-map or project compiler emulation. Test warm
reuse, provider edit, deletion and ambiguous modules.

### M3g.3 — React handler signal
Filter intrinsic lowercase tags in the native opt-in JSX rule, preserving
custom and member component arrow/bind cases. Mark S6480 related, not
exact. Release UI scan: 210 -> 120, all retained coordinates present
before, same hotspots. No change to thresholds. Rebuild and verify the
engine catalog: updating the wrapper alone cannot change native rules.

### M3g.4 — independent web comparison
Matched 49 TS/TSX files (Pinia src 18, Zustand src + tests 31; excluded
two declaration files on both sides). Sonar local default compiler options,
no dependency installation. CLI web for Pinia and React for Zustand.
Frozen hashes and labels under compat/web/history. See README for replay.

| Rule candidate | Same line and rule | Sonda only | Sonar only |
|---|---:|---:|---:|
| S7735 negated condition | 5 | 0 | 0 |
| S3358 nested ternary | 9 | 0 | 0 |
| S6582 optional chaining | 8 | 1 | 0 |
| S1128 unused import | 4 | 0 | 0 |
| S3504 var | 0 | 2 | 0 |
| S7764 globalThis | 0 | 0 | 22 |
| S4325 redundant assertion | 0 | 0 | 28 |

Relative precision 26/29, recall 26/76 on mapped coordinates only.
147 Sonar and 565 Sonda observations outside this mapping. Different
profiles, missing dependencies and parser warnings constrain interpretation.
These are not ground-truth precision or product-wide equivalence. The
current assertion subset did not recover the 28 independent examples or
56 on ae2bb6cf. Next: compiler-aware nullability and generic narrowing.

Scaled M4 vs M3g release, 3 alternating runs per build, medians (ms):
cold 5796.9 / 5786.0, warm 926.3 / 548.4, edit 1161.2 / 928.9,
fresh edited 6049.9 / 6105.3. No universal speed guarantee. Same 624
edges and 32 hotspots, 720 fewer intrinsic handlers on eight UI copies.

### M3h.1 — globalThis
Enable S7764 in the locally signed web pack. Enabling the old member-only
query recovered 5/22. Matching identifier references with memoized binding
checks recovers 22/22 with one additional self receiver (Pinia file-saver.ts
line 17). Do not tune to a fixture or automatically rewrite fallback code.
Conservative file-wide suppression can miss mixed scopes. Rebuild the
local engine and install its matching catalog in a fresh preview home.

### M3h.2 — compiler reference, not a default dependency

Run `node compat/web/compiler.cjs /trusted/typescript/lib/typescript.js EXPORT strict`
(or loose) with an operator-provided, trusted 5.9.3 installation outside the
target. Run `node compat/web/compiler_test.cjs compat/web/compiler.cjs /trusted/typescript/lib/typescript.js`
for controls. Only plain TS exports; no project config, plugins or dependency
installation. Type identity is a candidate, not proof of removable syntax.

Three fresh processes per mode, Pinia / Zustand respectively: strictNullChecks
on matched 0/17 and 2/11 S4325 locations (0/2 candidates); off 7/17 and
9/11 (8/9 candidates). 90–110 compiler errors with dependencies missing.
Median wall seconds on: 0.45/0.60, off: 0.44/0.62; process peak RSS up to
279/340 MiB rounded up. Full native CLI with fresh caches: 0.74/1.17 s,
CLI process RSS up to 21/29 MiB (not summed children), no assertion matches.
Different workloads: adding the compiler would incur extra work and exceed
the memory target alone. Keep it offline for experiments only.

### M3h.3 — bounded null and generic flow

Reuse the TypeScript tree and prove immediate returns or sole call arguments
after a matching guard. Check declared union and generic binding, invalidate
older web cache entries, reject intervening mutations and shadowed undefined.
Eight flow controls plus a shadowing case. Frozen 49-file replay: 1/28 S4325
locations (Zustand devtools), no additional assertion locations. This is a
local proof, not inference through arbitrary calls or declarations.

### M3h.4 — configuration-sensitive assertions (partial recovery)

Cache unresolved postfix locations separately and evaluate them on every
publication, including warm scans. Require a plain root tsconfig.json with
only compilerOptions and explicit strictNullChecks:false; do not infer it
from missing config, JSONC, inheritance, scoped or nested projects. Controls
toggle settings on the same source, preserving two occurrences on one line.

Original exports remain at 1/28 S4325 with zero extras. Disposable copies
with explicit loose semantics match 9/17 Pinia and 4/11 Zustand, with 9+4
additional locations. This counterfactual is NOT the default score; reference
settings are unknown. Full type/call resolution and parity remain open.

### M3h.5 — expanded paired scoring

[Per-rule scorecard](compat/web/scorecard.md): 25 additional catalog pairs.
Holding the expanded mapping constant moves matched locations from 107 to
130 of 166 (64.46% → 78.31% recall); 140 → 141 additional predictions.
Do not conflate mapping coverage, agreement and verified accuracy.

### M3h.6 — bounded syntax reuse and semantic cache

Use a tree cursor, share scope walks, cache prepared statements and retain
only imports needed by assertions. Within one scan reuse matching JS/TS
bytes and extension (up to 4096 keys); rebind observations and re-link
relative imports separately. Path-specific disk reuse counts are unchanged.

Three alternating release rounds against the pre-optimization binary on
the same Mac and signed packs. Repeated UI fixture (eight copies, 593 web
files): median cold 5504.8 → 4964.1 ms, warm 526.0 → 508.5, single edit
826.4 → 826.3, full edited 5820.9 → 5274.6, restored 841.7 → 833.3.
Peak sampled process tree including benchmark harness 146.27 MiB across
both builds. Serialized cache bodies 60285 → 33544 bytes, not DB size.
Exact cross-build parity for stable fields, observations and 624 edges;
warm/edit/full/restore regression checks passed. Installed preview replay
retained 130/141/36 matched/extra/missed. The cold gain depends on repeated
inputs; edit time is effectively unchanged. No universal speed guarantee.

Installed .NET regression (one cold/warm pair): 32.998 s / 392 ms;
sampled peaks 252.55 / 145.34 MiB. Native and normalized snapshot parity
passed; the target still fails its own gate. This does not establish three
consecutive cold passes or a hard memory cap.

### M3i.1 — test harness nesting

All 132 unmatched nesting locations came from six Vitest files. Count
application functions inside tests, not directly named suite, case or hook
callbacks with a corresponding runner import. No filename exclusion.
Controls retain fifth-level findings inside tests and ordinary namesakes.
Heuristic: no alias or shadow resolution, bounded import/ancestor search.
Same paired replay: 5/5 nesting hits, 132 → 0 extra; overall 130/9/36
matched/extra/missed. Agreement is not independent defect verification.

### M3i.2 — exact generic returns

Require a direct return, a bound generic and identical parameter, target
and explicit return types. Reuse parameter scope checks. Positive block
and arrow controls; reject narrowing, mutation, any and different types.
Paired S4325 unchanged at 1/28. This does not infer library types across
closures or turn unresolved casts into findings.

### M3i.3 — conservative JSONC null settings

Replace the plain JSON reader with a bounded (64 KiB) non-executing
JSONC reader. Accept comments and trailing commas; preserve quoted strings
and token boundaries. Require explicit strictNullChecks:false, rejecting
duplicate keys, inherited or scoped roots and symlinks. Re-evaluate on
warm scans. This does not load plugins or follow extends/references.

### M3i.4 — global replacement on typed strings

Recognize global regex replacement on known TS strings, including direct
string parameters and bounded replacement chains. Keep regex and callback
semantics; no automatic edits or literal substitution. Preserve the JS
fixed-pattern policy. Unknown receiver, nested shadow and non-global controls.
Native tests: 1358 passed, one timing test ignored. Matched S7781 0 → 5/5;
paired 135/9/31 (93.75% precision, 81.33% recall). Remaining misses:
27 S4325, one each S7787, S7721, S4144 and S6571.

### M3i.5 — independent React and Vue

[Reproduction and limitations](compat/web/scorecard.md#m3i5--independent-source-only-replay).
Global test evidence resolved the additional React nesting gap without
excluding test files. All 15 nesting labels matched across four exports.
Native 1359 passed, one ignored timing test. Independent fixture gate red;
do not equate the clean fork with benchmark quality or analyzer parity.

### M3i.6 — pooled scoring and installed-release regression

[Four-export scorecard](compat/web/scorecard.md#m3i6--pooled-regression).
Compare mapped coordinate totals, never average per-rule precision.
1531 reference occurrences, 824 → 844 matches, 1596 → 340 extra.
S4325 remains partial (1/449). No full compiler dependency.

Six order-balanced rounds of installed M3h vs M3i on the same repeated
593-file UI. Median milliseconds cold 5090.20 → 5072.45, warm 533.00 →
533.95, edit 862.35 → 861.05, full edited 5380.65 → 5348.00, restore
853.00 → 851.15. Peak sampled including harness across both 151.75 MiB.
All cache/graph comparisons passed. Within observed variation, not a claim
of universal acceleration. First three rounds alone: 5079.5 → 5090.4 cold,
524.9 → 536.6 warm; extended with reversed order to balance the series.

Installed macOS ARM64 preview, three fresh .NET homes with offline packages
followed by unchanged replays. Cold 34.335/33.857/33.790 s, sampled peak
251.72 MiB; warm 440/388/381 ms, peak 145.59 MiB. All six preserved native
results and normalized ordered diagnostics/graph. Target gate still red.
These observations are not a hard cap or a distribution certification.

### M3j.1 — unresolved assertion inventory

Replay M3i hashes, subtract matched coordinates as multisets. Of 449
S4325 labels, 448 remained: 104 identifier, 95 call and 64 member/other
postfix assertions; 70 generic, 57 named, 17 any, 5 compound, 18
primitive/other casts and 18 mixed ranges. All intersected syntax nodes.
These are evidence needs, not proven causes or permission to drop assertions.
Offline only: pipe a JSON array of {project,path,source,lines} with
one-based unmatched line numbers to
`node compat/web/classify.cjs /trusted/typescript/lib/typescript.js`
(5.9.3). No compiler in the standard scan or source in the output.

### M3j.2 — relative module chains

Resolve named, aliased re-exports of typed primitive constants against
the current inventory on every scan. At most 16 modules; cycles, ambiguous
paths, missing sources, type-only and bare-package exports do not prove
a type. Warm integration fixture changes the leaf while the consumer and
barrel stay cached. No dependency execution, star exports or package lookup.

### M3j.3 — local interface and generic member evidence

Prove direct property returns on required primitive fields and single
parameter interfaces instantiated with a primitive. Do not infer through
nullable unions, optional access, merged declarations, inheritance or
generic shadowing. Nine synthetic cases; M3j.2 and M3j.3 retained the
same four-project counts (844/340/687). Still only 1/449 S4325; neither
fixture gains nor explicit null settings justify guessing external types.

### M3j.4 — React hook context

Use named testing-library renderHook imports and verified React memo /
forwardRef bindings. Allow only the direct first callback. Retain nested,
shadowed, conditional and dependency diagnostics. Distinguish Jest/Vitest
fake/real timer controls without excluding other namespaced use* calls.
React Hook Form: 762 → 8 hook-context observations; retain two order and
two dependency observations. The eight require review (table callbacks
and type tests). No blanket suppression or claim of confirmed defects.

### M3j.5 — native TypeScript 7.0.2 evaluation

Offline macOS lab: `python3 compat/web/tsgo.py /trusted/native/tsc EXPORT strict`
or loose (strictNullChecks only). Add single and GOMEMLIMIT=180MiB for the
constrained trial. Compiler external to target, no emit/config expansion,
TS/TSX only. Three runs per mode/profile; strict medians in ms / peak MiB:

| Export | Files | Native tsc | Constrained tsc | Full Rust scan |
|---|---:|---:|---:|---:|
| Pinia | 18 | 40.2 / 69.3 | 60.4 / 65.7 | 759.6 / 54.9 |
| Zustand | 31 | 46.0 / 85.8 | 70.4 / 75.1 | 1185.7 / 72.4 |
| React Hook Form | 290 | 536.6 / 478.5 | 3445.8 / 362.0 | 3158.5 / 90.9 |
| Element Plus | 903 | 168.5 / 260.9 | 417.4 / 196.9 | 3219.1 / 83.2 |

Different workloads: compiler invocation only (child max RSS in bytes on
macOS), versus fresh CLI process tree sampled every 2 ms, including native
rules, packs and reports. No Vue SFC interpretation by tsc. Unresolved
dependencies produced many diagnostics; not comparable issue counts.
A control with three unnecessary casts/assertions, one necessary postfix
and a deliberate mismatch produced only TS2322. Removing all assertions
added a second TS2322 under strict null checks, not loose. No direct S4325
signal demonstrated. Keep external and optional: no packaging, default
network dependency, engine substitution or quality-gate change.

### M3j.6 — installed preview and semantic cache regression

Alternate installed M3i and M3j on the repeated UI fixture, six trials
each. Median elapsed ms (local macOS ARM, 593 web files, 624 edges):

| Phase | M3i | M3j |
|---|---:|---:|
| Cold | 4939.75 | 4926.00 |
| Unchanged | 523.35 | 518.25 |
| Edit | 839.60 | 830.10 |
| Full edited | 5260.10 | 5235.85 |
| Restore | 837.65 | 841.20 |

Sampled peak across both versions including harness: 152.16 MiB.
Restore was 0.42% slower; no universal speedup claimed. Warm/edit/restore
reused 593/592/593 entries. Separate CLI checks toggle imported hook
identity and generic nullability, then restore both from cache. See
[installed replay](compat/web/scorecard.md#m3j-installed-replay) for
quality limits. No new runtime or reduced rule set.

Offline .NET regression on the private reference (three fresh homes,
prepopulated packs and offline dependencies): cold 32.863 / 32.339 /
32.590 s; warm 378 / 368 / 431 ms. Highest sampled process-tree RSS
250.86 MiB, not a hard limit. All six matched native results (901 files,
834 C#, 3065 issues, five report warnings, target gate failed as expected)
and ordered semantic diagnostics and 16231 edges after generated filename
normalization. No private source published.

### M3k.1 — immutable TypeScript narrowing

A negative truthiness check with an unconditional return or throw narrows
a preceding local const (including a direct tuple element) for subsequent
uses in the same block. Limit traversal to 16 ancestors, 24 preceding
statements and 32 tuple slots. Do not cross callbacks or infer stability
for mutable variables. Reuse existing flow source fingerprinting; installed
CLI verified cold, warm, guard removal and restoration. One new match,
none lost in the [four-export replay](compat/web/scorecard.md#m3k1-immutable-guard-replay).

Six alternating installed trials on the 593-file web fixture, M3j to
M3k.1 median ms: cold 4929.45 → 4939.95, unchanged 520.2 → 527.3,
edit 843.25 → 828.90, full edit 5230.4 → 5239.5, restore 840.95 → 831.70.
Peak sampled across both versions with harness 151.28 MiB. Small mixed
differences, not proof of zero overhead. No .NET timing claim.

### M3k.2 — Resolve effective TypeScript null settings

Use nearest tsconfig.json, explicit strictNullChecks before strict,
and up to eight local JSONC configs via relative .json extends. Recompute
per directory per scan, not per file. Reject unresolved, cyclic, scoped,
symlinked and package configurations. No implicit loose default. Warm
checks change inherited settings without re-parsing the source. Pinned
replay unchanged: 845 matched / 340 extra / 686 missed.

### M3k.3 — Track block-local primitive bindings and assignments

Construct a bounded symbol table on demand for direct returns in the
first 32 statements of a block. Track initialized const/let and compatible
literal writes. Stop at calls, closures, branches, nested scopes and
unknown initializers. Preserve literal widening distinctions. Positive
and negative controls pass; pinned coordinates and 4309 edges unchanged.

### M3k.4 — Infer direct primitive function returns

Index unique same-scope declarations with one literal return, zero
parameters and compatible primitive annotations. Match direct calls in
initializers or returns. Reject optional calls, overloading, ambiguous
names, mutations, async, generic and nullable signatures. The optional
call control caught an unnamed punctuation token; require the simple
two-child call shape. Four-export replay retained 845/340/686.

### M3k.5 — Propagate function results across relative module edges

Reuse the local declaration index for exported functions, distinguishing
call results from constant values. Follow named imports and re-exports
through the graph resolver without requiring graph publication. Reject
default exports, type-only edges, cycles, stale or ambiguous providers
and incompatible call shapes. Tests swap function/constant/nullable
providers behind an alias. No coordinate change on pinned exports.

### M3k.6 — Reuse semantic resolutions within each importer snapshot

Memoize relative symbol resolutions and misses per importer in a single
publication. Keep disk caching limited to versioned per-file facts; never
persist a decision about another module. Installed controls cover provider
edit, removal, restoration, config override, cycle and duplicate prevention.
[Four-export results](compat/web/scorecard.md#m3k6-installed-replay):
845 matched, 340 extra, 686 missed. No measured recall gain.

Six alternating installed trials, 593 web files and 624 edges. Median ms:

| Scenario | M3k.1 | M3k.6 |
|---|---:|---:|
| Cold | 4920.20 | 4920.55 |
| Unchanged | 517.15 | 520.70 |
| Edit | 822.70 | 829.35 |
| Full edit | 5241.80 | 5250.45 |
| Restore | 824.70 | 831.60 |

All medians slightly higher (under 0.84%); observed ranges overlap.
No claim of zero overhead. Peak sampled including harness across both
versions: 151.98 MiB. Warm/edit/restore reused 593/592/593 entries.

Private offline .NET control, three fresh homes with preinstalled packs
and dependencies: cold 32.684/32.434/32.391 s, warm 346/341/336 ms,
peak sampled 252.48 MiB (not a cap). All six matched the native reference
and ordered semantic results after generated filename normalization
(16231 edges). Target remains red, 3065 issues and five report warnings;
the fork gates are separate.

### M3l.1 — Trace S4325 to typed analysis and isolate null settings

[SonarJS rule mapping](https://github.com/SonarSource/SonarJS/blob/master/packages/analysis/src/jsts/rules/README.md)
and cached 12.3.0.39932 bridge: S4325 decorates typescript-eslint
no-unnecessary-type-assertion. The bridge filters some generic call
casts, any/unknown conversions and strict nullable unions. Both archived
scanner logs found zero tsconfig files. That does not prove exact inferred
compiler flags, plugin version for each scan or production semantics.

Offline reference: 1241 TS/TSX files excluding declarations, four
SHA-pinned exports. One TypeScript 5.9.3 Program per project, ESNext,
Bundler, JSX preserve, types [], strictNullChecks toggled. ESLint
9.39.2 Linter with parser and plugin 8.79.0, only the above external
rule, inline directives disabled. No project configs, scripts or installs.
Path/line multiplicity against 449 frozen labels (matched / extra):

| Mode | Pinia | Zustand | React Hook Form | Element Plus | Total |
|---|---:|---:|---:|---:|---:|
| Strict | 10/4 | 5/18 | 21/25 | 175/111 | 211/158 |
| Loose | 17/4 | 11/21 | 120/50 | 300/231 | 448/306 |

The sensitivity is real; the upstream rule alone is not SonarJS. Missing
dependencies and missing configs matter. Do not default to loose mode or
convert all postfix assertions into issues. Keep the experiment isolated.

### M3l.2 — Measure isolated Oxc scope and reference analysis

Oxc 0.158.0 (allocator, ast, ast_visit, parser, semantic, span) in a
separate Rust 1.97.1 release binary. One allocator per file. Parse using
extension, build semantic model, count symbol and reference stats, group
names by scope and visit as, satisfies, angle and non-null expressions.
Shadow fixture and TSX control: 10 symbols, 6 references, one name in
multiple scopes and four assertion-like nodes. No product dependency.

| Plain export | Files | Symbols | References | Assertion-like | ms | MiB |
|---|---:|---:|---:|---:|---:|---:|
| Pinia | 18 | 991 | 2750 | 89 | 4.2 | 3.44 |
| Zustand | 31 | 2737 | 7694 | 184 | 7.0 | 4.64 |
| React Hook Form | 289 | 17513 | 58073 | 1202 | 25.7 | 7.25 |
| Element Plus | 903 | 25360 | 76813 | 2083 | 40.5 | 6.44 |

Three fresh processes, median elapsed with 2 ms polling; separate
macOS time -l max RSS runs since short processes elude sampling.
Zero parser and builder diagnostics does not mean type correctness.
No project resolution, type checking, S4325 rule, reporting or caching.
Keep as a binding candidate, not a second parser in the default path.

### M3l.3 — Evaluate Biome and Oxlint reuse boundaries

[Isolated controls and license inventory](compat/web/engines.md).
The typed Oxlint backend and Biome style rule disagree on a nullable
parameter. No equivalence or distribution approval inferred. No added
runtime dependency or code copied from those tools.

### M3l.4 — Compare typed and syntax-only candidate engines

[Three-trial benchmark and coordinate counts](compat/web/engines.md#m3l4-measurements).
Oxlint typed exceeded 256 MiB on both large exports. Biome's constituent
rule matched 138/139 with zero extras. Compare individual rule families,
not total CLI times. Only a native, single-pass improvement proceeds
to the integration trial.

### M3l.5 — Rank mapped gaps by impact and strength of evidence

[Admission criteria](compat/web/engines.md#m3l5-impact-and-admission-order).
Preserve security review signals and require type or data-flow evidence
for reliability rules. Trial neutral unknown intersections first, without
remapping labels, modifying suppression policy or changing native gates.

### M3l.6 — Recognize neutral unknown intersections in the web pass

Independent Rust implementation using the existing TypeScript syntax
tree and source-keyed cache, no second parser or subprocess. Report the
line of the neutral operand in T & unknown or unknown & T. Skip unions,
value expressions, nested type arguments and ambiguous unknown pairs.
Avoid building a function declaration index for text without the
function keyword. Native findings and gates remain separate. Installed
[scorecard](compat/web/scorecard.md#m3l6-installed-replay): 111 additional
mapped matches, zero losses or additional unmatched locations.

| Installed web median ms | M3k.6 | M3l.6 |
|---|---:|---:|
| Cold | 4934.30 | 4930.90 |
| Warm | 520.75 | 518.55 |
| Edit | 824.55 | 823.90 |
| Full edit | 5244.95 | 5245.45 |
| Restore | 823.05 | 823.65 |
| Element Plus cold with graph | 3933.95 | 3922.00 |
| Element Plus warm with graph | 434.30 | 431.05 |

Six alternating trials on 593 web files, 154.08 MiB combined sampled
peak including harness. Four alternating fresh-home pairs per version on
the full Element Plus export, 1068 warm entries reused each time; process
tree peak rose from 83.73 to 88.88 MiB. All warm results retained the
111 findings. Small differences do not establish a general speedup.

Offline .NET regression: cold 32.630/32.516/32.400 s; warm
409/346/326 ms. Highest sampled RSS 252.02 MiB. All six preserved
reference findings and ordered semantic diagnostics and 16231 edges
after generated filename normalization. The private target still fails
its own gate (3065 issues), independently of fork validation.

### M3m.1 — Add opt-in Oxc analysis to the scanner graph build

Build with local-m3,oxc-lab to evaluate Oxc 0.158.0 on --graph.
Existing report-listed JS/TS/TSX inputs only; no project loading or
source execution. web_analysis in graph.sqlite records per-file symbols,
references and scopes or parsed=0 on failure. Not type checking or Vue
SFC analysis. The default build has no Oxc runtime; the experiment keeps
the original parser for parity until a replacement proves complete.

### M3m.2 — Index lexical scopes, bindings and resolved uses

Experimental graph snapshots now separate same-name bindings by
(path,id), store their UTF-8 byte positions and lexical parent chain in
web_bindings and web_scopes, and retain typed read/write references in
the per-file index. Unresolved references count toward totals but do not
invent a target. A shadowed parameter fixture verifies binding identity.

### M3m.3 — Link resolved calls, component uses and variable references

[Query recipe and bounds](compat/web/semantic-graph.md). The lab graph
adds web_refs and a Markdown pointer, not inline source or another
mandatory report. Direct call, component, type, read, write and update
roles use lexical IDs, not string matching. Owner discovery stops at
anonymous function boundaries or 32 ancestors. Legacy edges unchanged.

### M3m.4 — Distinguish unused bindings from overwritten initializers

The experimental web_candidates table separates S1854, S1481 and
S1128 candidates. Across the four exports: four imports (all already
matched), fourteen unused variables (all native, no S1481 labels), four
assignments (two already matched, one new match and one new unpaired
location). The extra initializer is immediately overwritten; do not
infer a defect solely from the mismatch. JSX factory control removed
20 ambiguous React imports. No native suppression or counter changes.

### M3m.5 — Evaluate shadow-aware reliability and security review candidates

Two experimental rules in the isolated graph, not the native gate:
async Promise executors and wildcard message target origins. Synthetic
control found two executor forms and one review location, ignoring
specific origins, other receivers, local shadows and synchronous
executors. Neither rule produced new rows on the four pinned exports;
no accuracy claim or automatic promotion.

### M3m.6 — Cache semantic facts and select the standard scanner

Keep Oxc optional. The graph preview caches per-file evidence in a
separate versioned SQLite store, recomputes joins and republishes the
graph. An installed fixture verified 0/2/1 cache hits for cold, unchanged
and one-file edits and checked caller/target joins. See the
[query guide](compat/web/semantic-graph.md) and [installed comparison](compat/web/scorecard.md#m3m6-installed-replay).

Promote only the bounded two-branch initializer check in the existing
TypeScript traversal. Retain the previous safety controls; do not merge
all experimental suggestions. Standard and lab builds scored 957/340/574.
No change to native findings, gates or graph edges. No blanket suppression.

| Median elapsed ms | M3l.6 | M3m.6 standard |
|---|---:|---:|
| Cold | 4933.45 | 4913.65 |
| Warm | 521.75 | 514.10 |
| Edit | 829.85 | 832.40 |
| Full edit | 5264.30 | 5248.85 |
| Restore | 834.60 | 826.05 |

Six alternating installed trials, 593 web files, peak including harness
151.33 MiB. Small differences; edit +2.55 ms. Four alternating Element
Plus trials with graph: standard 3934.00/431.85 ms cold/warm, lab
4046.15/511.40 ms; process-tree peaks 83.08/82.92 MiB respectively.
All 903 lab entries reused when warm, yet the richer graph still costs
about 18.4% more warm time. Do not enable a second parser by default.

Offline .NET regression with the installed standard scanner: cold
32.994/33.121/32.869 s, warm 417/334/341 ms. Sampled peak 250.98 MiB,
not a hard cap. All six preserved the native reference and ordered
semantic diagnostics and 16231 edges after generated filename normalization.
The private project's own gate remains red with 3065 issues.

### M3n.1 — Reuse verified graph snapshots

Revalidate report inputs before reusing a complete graph. Keep one bounded, checksummed private copy per root and flavor. Changed sets rebuild relations with existing per-file semantic reuse; no partial cross-file invalidation. Cache failures fall back to rebuilding.

### M3n.2 — Evaluate partial Oxc substitution

[Decision and screen](compat/web/semantic-graph.md): 76 candidates, no outgoing edges, insufficient evidence for replacement. Preserve parser behavior.

### M3n.3 — Query historical definitions and callers

Add definitions, references, callers and dependencies while preserving the one-argument graph syntax. Keep Oxc usage IDs scoped to their file; require explicit analysis selection.

### M3n.4 — Trace possible impact across consumers

Add bounded incoming traversal with historical attribution, exact file selection and a cyclic fixture. Impact includes possible consumers, never guaranteed runtime reachability.

### M3n.5 — Bound external assistant context by UTF-8 bytes

Compose historical Markdown from local graph queries, with explicit truncation and a whole-document byte budget. No embedded model or publication.

### M3n.6 — Verify installed graph previews

On macOS ARM, compare M3m.6 and M3n installed binaries in alternating
order on Element Plus with --graph and fresh pack homes (four pairs
per flavor, median ms, sampled peak MiB across cold and warm runs).

| Flavor | Cold old → new | Unchanged old → new | RSS old → new |
|---|---:|---:|---:|
| Standard | 4016.45 → 3980.50 | 434.05 → 243.90 | 86.02 → 88.20 |
| Oxc lab | 4085.75 → 4120.70 | 514.85 → 260.00 | 86.75 → 88.38 |

Unchanged runs improved by 43.8% and 49.5%. Oxc cold median increased
0.86%; four pairs do not establish cold non-regression. Keep lab optional.
Cache reuse is whole-snapshot on exact matches; edits still rebuild base
relationships. The private cache stores up to 128 MiB of SQLite payload
per workspace/flavor plus its envelope, not an aggregate disk quota.

Both builds preserved all 4309 base edges and native inventories, gates,
hotspots and web finding multisets across four pinned exports. The web
comparison against historical labels remains 957 matched / 340 extra /
574 missed (73.79% precision, 62.51% recall). These are not graph accuracy
metrics. Oxc local binding IDs do not imply cross-module call resolution.

For one indexed direct call per export, check definitions, references,
callers, dependencies and impact, then time five separate context processes.
Default Markdown bytes / median ms: Pinia 3575 / 6.88, Zustand 1918 / 7.76,
React 3992 / 18.35, Vue 3973 / 25.98. A 512-byte budget produced 427–485
bytes. No token savings measured; selected context is not a complete report.

Installed .NET reference runs: cold 32.874/32.087/32.088 s, warm
324/411/385 ms, sampled peak 252.02 MiB. Six native comparisons passed
and normalized semantic outputs matched. This is not a hard RAM cap.
The target retains 3065 issues and fails its own quality gate.

### M3o.1 — Reuse unchanged file relationships after edits

Cache source-local graph facts in two best-effort private stores. Edits reuse unaffected entries; changes to the path inventory invalidate resolution. Global joins, API matching and publication still run on edits. Compare edited and deleted inputs against clean extraction.

### M3o.2 — Resolve direct calls across named web imports

Reuse Oxc binding IDs and explicit function exports without a second parse. Use unique base import targets; preserve lexical shadowing and reject type-only imports. See compat/web/semantic-graph.md.

### M3o.3 — Bridge verified Roslyn calls into the web and file graph

Reuse the bounded relations reader, require matching run and C# inventory, retain symbol evidence separately and project uniquely located method calls into traversal. Merge after restoring the base cache, never into the shared cache.

### M3o.4 — Connect HTTP controllers to local constructor dependencies

Follow frontend imports through literal API routes and HTTP constructor parameters. Resolve only unique local simple type names. Test an end-to-end path and reject duplicate service declarations. Keep static type evidence distinct from Roslyn calls.

### M3o.5 — Prioritize changed paths in bounded Markdown

Add an explicit --changed path to context. Show direct impact ahead of the symbol summary under the same global byte cap. Reject paths absent from the selected report, with no filesystem fallback.

#### M3o.3 follow-up — batch evidence

Large-project validation identified a separate NDJSON path. Import it only
from the current private run after the native/compiler inventory check,
verify row counts, namespace IDs by project and omit unindexed evidence.

### M3o.6 — Bind reusable batch graphs and measure installed previews

[Web measurements and controls](compat/web/semantic-graph.md): preserve
4309 prior edges, add 2916 lab calls, improve edited medians by 17.1%.
Verify the materialized batch by report inputs and NDJSON content.

Private .NET regression: 834 C# files, 3065 existing target issues, exit 3.
Native and normalized semantic results matched. Standard no-graph paired
cold medians M3n 36.149 s, M3o 35.485 s; warm 530 vs 494 ms (three pairs,
before batch-only cache change). Initial M3o cold 35.720/35.455/36.367 s.
The 35 s target was not consistently met.

With --graph, one cold pair: M3n 39.029 s, M3o 38.244 s, sampled M3o peak
252.11 MiB. Of 16231 batch records, 16034 had indexed source evidence;
197 stayed only in NDJSON. SQLite has 2797 file edges, including 2307
Roslyn call projections. Eight additional warm samples in two series:
M3n median 547.5 ms, M3o 510 ms, with M3o outliers up to 1209 ms.
Do not promote optional modes or claim strict latency acceptance.

### M3p.1 — Profile offline scanner stages without source data

Fresh standard build with graph and unchanged inputs: 37.952 s / 601 ms total, 250.80 MiB sampled peak. Native cold 10701 ms, supplemental 25865 ms (including selection 2449 and project execution 23197), graph 1289 ms. Both native and ordered normalized streams matched. Prioritize Roslyn project execution; SQLite alone cannot close the cold gap. Timings are opt-in.

### M3p.2 — Intern SQLite relationship names and index numeric keys

Preserve the semantic_edges projection while reducing repeated symbol/path text. Same source set as M3p.1: SQLite 21692416 to 8822784 bytes (-59.3%). Exact sorted parity for 16034 semantic rows, 2797 file edges and 8145 symbol records excluding internal IDs. Graph phase 1289 to 1266 ms cold and 122 to 107 ms warm in one pair; not a latency guarantee.

### M3p.3 — Reduce full project reparses in cold Roslyn batches

Bound snapshot requests to 208 trees when fewer compilations result. Keep sequential workers and full output. Fresh standard homes: 32.196, 32.977, 33.650 s; sampled peaks 253.03, 253.58, 253.59 MiB. All six cold/warm runs preserved native and normalized ordered semantic outputs. Prior balanced and oversized attempts are documented in compat/csharp14/README.md. Small memory margin; no hard cap.

### M3p.4 — Follow explicit named re-exports in the Oxc graph

Resolve bounded unique relative chains including aliases using the existing parse. Six focused tests cover direct calls, shadowing, named forwarding, cycles, ambiguity and erased types. Unsupported forms remain unresolved.

### M3p.5 — Unify historical Roslyn and web references for external assistants

Use callers, references and context against SQLite with C# or web evidence. Accept previous semantic tables and the compact view. Keep homonyms and coordinates distinct, omit declaration containment, and share one bounded result limit. No source or network reads.

### M3p.6 — Enforce offline regression evidence and restore conservative batch bounds

[Offline gate](README.md#offline-evidence-gate) checks fresh homes,
native/ordered-stream parity, timing, sampled memory, web controls
and context size. [Web results](compat/web/semantic-graph.md): 2921
named calls, all prior edges retained. Keep Oxc optional.

Performance acceptance: OPEN. The M3p.3 intermediate series passed, but
installed 208-tree runs hit the preventive 254 MiB stop twice; another
complete series took 35.579/33.671/33.455 s. Smaller heap and alternative
partitions did not reliably help. Restore 152-tree ranges above 200
sources, keep the snapshot-only JIT setting and full diagnostics.
Final standard cold 35.354/35.308/34.875 s, warm 488/476/481 ms;
peak 251.30 MiB. All six comparisons matched. The evidence gate
correctly failed on cold latency alone. No release promotion.

### M3q.1 — Measure Roslyn phases without logging project data

Fourteen batches: read 279 ms, parse 1161 ms, compilation setup 178 ms, diagnostics 11523 ms, graph 6052 ms. Fresh/unchanged 34.879 s/488 ms, peak 252.03 MiB. Native and both normalized ordered streams matched. Focus on binding, graph and repeated compilations; metadata-only requests are outside these phase counters.

### M3q.2 — Reject unbounded compilation reuse on measured memory pressure

One compilation per project hit the preventive 254 MiB stop (254.11 MiB at 17.528 s); no completed result or speedup claim. Retain independent bounded compilations. See the C# compatibility experiment for reproduction.

### M3q.3 — Retire small-project workers on projected RSS growth

Keep the absolute memory and request ceilings. The 18-project series and legacy fixture matched byte for byte, including two errors. Full-project pair 34.228 s / 456 ms, peak 252.48 MiB; native and normalized streams matched. One pair is not proof of a speedup.

### M3q.4 — Skip caller resolution for metadata-only targets

The graph phase measured 5.833 s vs 6.052 s in M3q.1, not an end-to-end speedup claim. Fresh/unchanged 35.649 s/476 ms, 251.80 MiB. Both retained native and ordered semantic parity. Series, dependency refresh and isolated graph tests passed. Reject eager reference arrays, display caching and graph-first binding; keep the lazy reference path.

### M3q.5 — Record three independent installed cold runs without rounding

Standard macOS ARM64 release build, three new homes, one unchanged replay each. Cold ms / peak process-tree MiB: 35671 / 251.34, 35281 / 251.97, 35004 / 251.62. Warm ms: 510, 466, 468. All six native comparisons and twelve normalized streams matched. All cold diagnostics and graphs were byte-identical to M3q.1. The offline gate failed on cold latency alone; even the best run missed by 4 ms. No reroll or threshold change. Background storage activity observed, no correction applied. Test corpus gate remains red, independently of fork quality.

### M3q.6 — Keep the installed candidate out of release

M3q.5 failed the strict cold gate (0/3). A separate replay of the prior M3p.6 installation took 35054/35431/34894 ms (1/3); median 35054 vs 35281 ms for M3q (+227 ms, 0.65%). Warm median 521 vs 468 ms. Sequential samples under variable host load cannot establish a consistent speed gain or non-regression. All nine cross-version cold pairs matched both ordered semantic streams byte for byte. No replacement of the previous installation. Four pinned web corpora in both modes retained baseline edges and findings. All twelve call controls passed. Next decision: isolate native and Roslyn time with interleaved controls before attempting bounded same-request metadata emission. Cold acceptance stays OPEN.

### M3r.1 — Interleave installed controls before native profiling

ABBA sequence, one cold and unchanged scan per private home, identical offline corpus, two native jobs, timing enabled. M3p.6 / M3q / M3q / M3p.6 cold ms: 34976 / 34083 / 34237 / 33847; native 9840 / 9515 / 9554 / 9503; snapshot execution 22435 / 22363 / 22556 / 21877. Warm 508 / 500 / 481 / 553 ms. Max sampled 251.62 MiB. All eight native and sixteen ordered stream checks passed. Within-control variation exceeds the difference of means. This is not the three-run qualification.

### M3r.2 — Profile native CSharp phases and individual rules in test builds

834 UTF-8 files, one thread with default rules: semantic 11578 ms, queries 2878 ms, parse 707 ms, facts 435 ms. Nested costs include SQL 1138 ms, unused private members 1044 ms, path 854 ms and SSRF 815 ms. Prioritize shared immutable candidate traversal, never share flow results or suppress checks. Core suite 1359 passed, 2 ignored; explicit synthetic and release profiling passed.

### M3r.3 — Share ordered CSharp sink candidates and index repeated word counts

Cache only immutable candidate nodes per function. Keep rule-specific flow, checks, findings and source order. Defer call resolution for unrelated names; preserve controller fallbacks. Cap large-scope word maps at 4096 entries with exact legacy fallback. Two new boundary tests, 1361 core tests passed; corrected a pre-existing Clippy match guard in the C++ module without changing its predicate. Two-job native ABBA: 8978 / 8621 / 8586 / 9030 ms. All four complete raw JSON values equal. Mean native time fell 4.45% in this sample; not an end-to-end claim.

### M3r.4 — Emit producer metadata within the bounded analysis request

Small complete producer requests can write a separate metadata-only companion before publishing their reply. Older workers and larger projects retain the two-request path. Direct synthetic check: identical analysis replies, public member present and private member absent. Dependency refresh and recovery passed with both workers; series matched legacy. Development pair 34039 / 422 ms, 253.75 MiB, all parity checks passed. Very little memory margin; not a qualification.

### M3r.5 — Reuse adjacent graph labels without retaining compilations

Cache only the last evidence path and source display key by symbol identity; release the symbol at each tree boundary. Check registration names before formatting DI types. Graph controls and series parity passed. Development pair before the explicit end-of-tree release: 33115 / 422 ms, peak 252.08 MiB, graph 5649 ms vs 5676 ms in M3r.4. All 1147 diagnostics and 16231 edges matched in order after normalization. No isolated speedup inferred from one pair.

### M3r.6 — Qualify the standard local preview

PASS on this installed macOS ARM64 corpus. Three consecutive standard cold scans with timers off: 32932 / 31937 / 31886 ms; peak sampled process-tree RSS 251.47 / 250.62 / 252.08 MiB. Unchanged 328 / 327 / 416 ms. No threshold changes. Full native parity, ordered diagnostics and graph byte-identical to M3q.1. Final native-only ABBA 9058 / 8559 / 8722 / 9016 ms with equal full JSON (4.39% lower mean). Four web replays per variant, twelve call controls, mixed edits and context budgets passed. Promote as the local evaluation reference only. Keep Oxc optional. The 32 s and 230 MiB stretch targets remain open. Next: investigate peak memory in isolated large ranges before expanding reuse.
