# C# 14 compatibility probe — HU-SONDA-004 / M3

Run from the repository root with Bash, jq, a preinstalled .NET 10 SDK, the verified fork binary described below, and an isolated QUALITY_HOME already provisioned with that same engine. Set absolute paths for SONDA_BIN, QUALITY_BIN, QUALITY_HOME, SDK_DIR (the SDK version folder), and REF_DIR (the Microsoft.NETCore.App.Ref package's ref/net10.0 directory). No package restore, source download, cloud, runtime execution of compiled fixtures, or corporate projects are required.

```bash
bash quality/compat/csharp14/check.sh "$(mktemp -d)"
```

The harness creates a private evidence folder, runs Roslyn directly with nullable checks and warnings as errors, and compares compiler language modes 13.0 and 14.0 under the **same** SDK. It scans only each one-file input directory. Check results.jsonl and the separate compiler logs, Markdown, engine and CLI JSON. Failure to compile valid C# 14, unexpected C# 13 diagnostics, lost warnings, missing files, mismatched issues or failure to mark parser warnings incomplete fails the probe. Require four clean scans, exit 3 for broken syntax and exit 1 with cs/identical-operands inside an extension block.

## Observed baseline

macOS arm64, SDK 10.0.203, reference assemblies 10.0.7, Roslyn 5.3.0-2.26219.105, local Sonda 0.4.1 and quality 0.1.0 before M1/M2 changes.

| Case | C# 13 | C# 14 | Sonda syntax warning | Engine / CLI exits |
| --- | --- | --- | --- | --- |
| Classic extension method | Accepted | Accepted | None | 0 / 0 |
| Extension block and property | CS1513, CS1022 | Accepted | Line 5 | 0 / 3 |
| Field-backed property | CS9260 | Accepted | None | 0 / 0 |
| Null-conditional assignment | CS9260 | Accepted | Line 5 | 0 / 3 |

All four engine reports indexed one C# file each, with zero issues and passing engine gates. Two still had syntax warnings. The CLI correctly reported incomplete results for those cases. No warning on the field keyword does **not** prove semantic support for synthesized backing fields. These are language probes, not a project-level SDK build, a framework compatibility claim or a SonarQube comparison. M3 remains open.

## M3a: local fork, Apple Silicon only

From the repository root, use Rust, jq and OpenSSL 3. Review the checkout before building. Supply a new private path outside the checkout. The local builder signs a digest and size for this build, embeds the public key in the paired CLI and discards the private key. This detects changes after packaging, not a compromised build or publisher. Never use an untrusted catalog. The original CLI, binary and catalog remain separate. A rebuild needs a new plan and fresh policy descriptors.

```bash
out="$HOME/quality-m3-preview"
bash quality/compat/csharp14/build-local.sh "$out"
export QUALITY_BIN="$out/quality" SONDA_BIN="$out/sonda"
export QUALITY_HOME="$out/home" QUALITY_M3_CATALOG="$out/catalog"
"$QUALITY_BIN" packs plan core --from "$SONDA_BIN"
# Review the plan before substituting its ID below.
"$QUALITY_BIN" packs install core --from "$SONDA_BIN" --plan PLAN_ID --confirm
# Set SDK_DIR and REF_DIR as above.
bash quality/compat/csharp14/check.sh "$(mktemp -d)"
```

No engine download in this mode. The report retains wire version 0.4.1; quality.packs.engine and Markdown identify 0.4.1-m3. Run the stock CLI again to switch back. Both the fork engine and optional graph use tree-sitter-c-sharp 0.25.1. File-scoped namespaces now own declarations; conditional invocations and documentation comments have new tree shapes. Cache format 2 prevents reuse of old syntax warnings. No compiler, extension method binding, semantic type inference or complete .NET project support is implied.

## M3b: syntax benchmark

Use the evidence folder printed by check.sh as INPUT and the SDK variables above. With tree-sitter 0.27.2 and both grammar crates in your local Cargo cache:

```bash
mkdir "$INPUT/classic" "$INPUT/modern"
cases=(control field extension conditional)
for ((i=0; i<200; i++)); do
  for group in classic modern; do
    n=2; if [[ $group = modern ]]; then n=4; fi
    sed "s/namespace Compatibility;/namespace Compatibility.N$i;/" \
      "$INPUT/${cases[i%n]}/Probe.cs" > "$INPUT/$group/$(printf 'Probe%03d.cs' "$i")"
  done
done
for group in classic modern; do
  for grammar in 0.23.5 0.25.1; do
    bash quality/compat/csharp14/native.sh "$grammar" "$INPUT/$group" > "$INPUT/$group.$grammar.csv"
  done
  bash quality/compat/csharp14/roslyn/run.sh "$INPUT/$group" > "$INPUT/$group.json"
done
```

Classic is the previous scanner's compatible subset (including field, not a C# 13 corpus). Modern adds the two regressions. Both probes preload sorted top-level files, warm up once and measure 31 full fresh-tree passes in one process. Native CSV: round (discard zero), files, files with syntax errors, nanoseconds. Roslyn JSON counts error diagnostics, not files. Compare medians, not error units. Neither benchmark includes process startup, I/O, compilation, semantic checks, scanner rules, graph construction or report generation. The SDK compiler can emit CS1701 building the helper against net10 reference assemblies; this is not a corpus diagnostic.

### Local decision (macOS arm64, 10 cores)

| 200-file corpus | Native 0.23.5 | Native 0.25.1 | Roslyn C# 14 | Old / new CLI |
| --- | ---: | ---: | ---: | ---: |
| Classic | 2.474 ms | 2.684 ms | 1.082 ms | 430.71 / 433.97 ms |
| Modern | 6.119 ms (100 erroneous trees) | 2.422 ms | 1.192 ms | 421.92 / 420.63 ms |

The old parser slowed down on error recovery. On already accepted syntax the new parser alone was **8.5% slower** (+0.21 ms per 200 files); this is not a universal speedup. Roslyn won the in-process syntax benchmark. That is not proof of faster end-to-end analysis: the .NET host, transfer and equivalent rule execution were not measured. Retain the native default for offline operation and reuse of rule and graph nodes. Next investigate an optional persistent Roslyn component only for semantic checks, measuring cold startup and peak memory before adoption.

CLI timings include verified packs, process startup, sandbox, rules and private reports. One warm-up pair plus 12 alternating pairs per corpus with the previous M2 CLI and the local M3 preview, no graph or coverage. Each scanned all 200 files with no issues. Missing coverage kept both runs incomplete (exit 3); modern syntax warnings fell from 100 to zero. The initial fork missed the classic CLI budget (+6.33%). The final preview streams SHA-256 through the existing ring dependency and allows five rather than four workers on hosts advertising at least ten logical CPUs. This trades potential CPU and memory for elapsed time, not an equal-worker engine benchmark. No integrity check, rule or sandbox was disabled.

Frozen M2 self-scan (353 files, four coverage inputs, six alternating pairs after warm-up): 4.090 s to 3.800 s (−7.09%). Same file hashes, zero issues, four identical web hotspot records and the same incomplete HTML/CSS scope. No claim of full web coverage. The self-scan and the C# language probes test different things.

## M3c: optional semantic worker experiment

This is a developer experiment, not an installed CLI feature. The .NET worker receives one local directory per line over private standard I/O. It parses top-level C# files and creates a fresh library compilation with only the net10.0 System.Runtime reference per request. It returns compiler error IDs, not source, and never loads a solution, restores packages, invokes generators or emits user assemblies. Only use the trusted, immutable synthetic fixtures above. The worker is not sandboxed like the native scanner. Do not use untrusted inputs, line breaks in paths or corporate code.

From the repository root on macOS with Python 3.13, the M3b fixture directories, SDK_DIR, REF_DIR and QUALITY_BIN set to the paired M3 CLI:

```bash
set -eu
umask 077
out=$(mktemp -d)
probe=quality/compat/csharp14/roslyn
export DOTNET_CLI_TELEMETRY_OPTOUT=1 DOTNET_NOLOGO=1
bash "$probe/build-worker.sh" "$out/worker"
worker=("$(command -v dotnet)" exec --runtimeconfig "$SDK_DIR/Roslyn/bincore/csc.runtimeconfig.json" "$out/worker/Worker.dll" "$REF_DIR")
mkdir "$out/small"
cp "$INPUT"/modern/Probe00[0-3].cs "$out/small/"
for folder in "$out/small" "$INPUT/classic" "$INPUT/modern"; do
  python3 "$probe/evaluate.py" "$folder" "${worker[@]}" > "$out/$(basename "$folder").json"
done
for count in 1 13 100; do
  for run in 1 2 3; do
    for ((n=0;n<count;n++)); do echo "$INPUT/modern"; done |
      /usr/bin/time -l "${worker[@]}" > "$out/$count-$run.log" 2> "$out/$count-$run.time"
  done
done
```

The harness warms up the CLI and one worker, then rotates three modes over 12 rounds. Native runs the CLI alone with the warmed worker idle. Fresh launches a separate worker during each CLI scan and waits for shutdown. Resident overlaps the same CLI scan with a request on the warmed process. Each wall time includes reading the native report and validating the sidecar response if requested. Fresh start is launch to READY with reference metadata loaded, not a cold OS cache or a completed compilation. Worker time includes file access, compilation, error collection and response. All modes retain identical native exit, inventory, issues, warnings, gate and hotspots or abort. CS0029 → clean → CS0103 checks for stale results on the same path. Worker failures abort the experiment; no helper failure is interpreted as a clean scan.

### M3c results: macOS arm64, .NET SDK 10.0.203, reference assemblies 10.0.7

| Synthetic corpus | Native wall | Fresh parallel wall | Resident parallel wall | Fresh startup | Fresh request | Warm request |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Four mixed files | 351.73 ms | 374.82 ms (+6.57%) | 352.84 ms (+0.32%) | 41.48 ms | 202.32 ms | 1.39 ms |
| 200 classic | 423.42 ms | 441.32 ms (+4.23%) | 424.46 ms (+0.25%) | 42.72 ms | 238.44 ms | 9.56 ms |
| 200 mixed | 425.38 ms | 442.70 ms (+4.07%) | 426.12 ms (+0.17%) | 42.44 ms | 264.44 ms | 10.95 ms |

Medians of individual columns are not additive. The 200 mixed files took 306.23 ms from fresh launch through diagnostics (median of paired sums). The resident benefit excludes initial startup and first request. The 108 measured comparisons preserved the native report fields, including incomplete exit 3 for missing coverage. No diagnostics on valid inputs. Real projects with dependencies, remote calls, graph generation, IPC across CLI invocations, and shipping .NET were not tested.

Separate macOS time measurements for the worker only, median peak RSS across three runs on the same mixed corpus: 117.75 MiB (1 request), 197.55 MiB (13), 392.97 MiB (100). These are not total machine memory or incremental physical memory of the combined process tree. Use external peak measurements because Process.PeakWorkingSet64 returned zero here. The JSON RSS field is a point sample.

An additional single 500-request stress run (same loop with count=500) reached 926.84 MiB peak; sampled RSS at 100/200/300/400/500 requests was 379/680/734/922/926 MiB. This does not establish a leak or steady state. Do not enable an always-on daemon. For M3d test bounded session reuse, explicit opt-in, memory limits and recycling, then remeasure startup amortization on project-scale semantic workloads. The native scanner remains unchanged.

## M3d.1: bounded optional session

Use the M3c setup (including the worker array and private fixtures). Run each stress command in a new macOS Python process; its only children must be Roslyn workers. No daemon, port, installation, change to the native CLI or automatic .NET download.

```bash
export PYTHONDONTWRITEBYTECODE=1
python3 "$probe/check_session.py" "${worker[@]}"
python3 "$probe/reproduce.py" endurance "$INPUT/modern" "${worker[@]}" > "$out/endurance.json"
for n in 1 2 3; do
  python3 "$probe/reproduce.py" stress "$INPUT/modern" "${worker[@]}" > "$out/stress-$n.json"
done
for folder in "$out/small" "$INPUT/classic" "$INPUT/modern"; do
  python3 "$probe/reproduce.py" paired "$folder" "${worker[@]}" > "$out/paired-$(basename "$folder").json"
done
```

Use bounded.Session with contextlib.closing and sequential requests only. Set [DOTNET_GCHeapHardLimit](https://learn.microsoft.com/en-us/dotnet/core/runtime-config/garbage-collector#heap-hard-limit) to hexadecimal 6000000 (96 MiB) only in the worker environment. The managed heap is not RSS. After each reply retire at 208 MiB sampled RSS or 512 requests, whichever comes first. Wait for exit before replacement, start lazily and close on session exit. Invalid memory readings or samples above 256 MiB fail the experiment. This is not an OS cap: one large request can exceed the target before the response. The supervisor does not retry failed work or merge diagnostics into the native report.

The stress harness checks macOS RUSAGE_CHILDREN maximum RSS after reaping all isolated workers, including startup, not just request-end RSS. The controls exercise real age-based replacements, forced low RSS thresholds, environment isolation, bad-to-clean edits, missing names and shutdown. Only the stress harness uses the actual 512-request lifetime for timing; the wall harness deliberately shortens it to six to amplify startup costs.

### M3d.1 results (same Apple Silicon host and SDK)

Three 500-request batches of the mixed 200-file corpus: unbounded M3c worker median 5.384 s, maximum peak 1017.66 MiB. A 128-request retirement policy kept peak at or below 158.64 MiB but took 6.116 s median. Retaining the 96 MiB managed heap setting and extending retirement to 512 requests reduced the median to 5.309 s, maximum peak 158.19 MiB. This short batch does not cross the final age boundary. Timings are noisy; no universal speedup implied.

| Fixture | Native median | Bounded median | Change | Native / bounded p95 |
| --- | ---: | ---: | ---: | ---: |
| Four mixed | 365.92 ms | 372.21 ms | +1.72% | 373.92 / 403.70 ms |
| 200 classic | 449.76 ms | 446.09 ms | −0.82% | 469.26 / 476.50 ms |
| 200 mixed | 460.49 ms | 452.66 ms | −1.70% | 586.57 / 472.83 ms |

24 observations per mode and fixture, blocks of 12 in native/bounded/bounded/native order. No resident during native blocks. Timed from before native submission to completion of both responses, including retirement and four starts per fixture. Nearest-rank p95 is descriptive only. Medians passed the +3% reference; small-project tail latency did not (maximum 556.53 ms bounded vs 385.03 ms native). The two paths kept identical native inventory hashes, warnings, issues, gate, exit and hotspots. Expected exit 3 from missing coverage is not a passing project scan.

A separate 1,537-request endurance run (307,400 file visits) took 15.648 s across four sequential workers with three actual age retirements and reached a 162.16 MiB peak. All diagnostic expectations held. This is synthetic evidence for the optional prototype, not a guarantee for large solutions.

## M3d.2: multi-project .NET 10 semantic experiment

The optional worker accepts a second absolute argument, the local ASP.NET Core reference pack. The supervisor reads the synthetic solution and sends a topologically ordered manifest over private standard I/O. The worker builds a separate in-memory compilation per library, sharing direct and transitive compilation references without emitting assemblies. Results include compiler error IDs, project, file, line and column (one-based UTF-16). This tests compiler binding, not container execution, service lifetime analysis, security rule parity or the persistent graph.

### Reproduce

Run from the repository root using the M3c SDK, REF_DIR and QUALITY_BIN settings, plus ASP_REF_DIR pointing to Microsoft.AspNetCore.App.Ref/10.0.7/ref/net10.0. Use a trusted SDK with the installed net10.0 targeting packs. Build a fresh worker; the old M3c binary does not understand project manifests.

```bash
set -eu
umask 077
export PYTHONDONTWRITEBYTECODE=1 DOTNET_CLI_TELEMETRY_OPTOUT=1
probe=quality/compat/csharp14/roslyn
out=$(mktemp -d)
bash "$probe/build-worker.sh" "$out/worker"
worker=("$(command -v dotnet)" exec --runtimeconfig "$SDK_DIR/Roslyn/bincore/csc.runtimeconfig.json" "$out/worker/Worker.dll" "$REF_DIR")
python3 "$probe/check_session.py" "${worker[@]}"
worker+=("$ASP_REF_DIR")
python3 "$probe/fixture.py" --verify
python3 "$probe/check_projects.py" "${worker[@]}"
python3 "$probe/fixture.py" "$out/small"
python3 "$probe/fixture.py" "$out/large" 196
for n in 1 2 3; do
  python3 "$probe/reproduce.py" stress "$out/large" "${worker[@]}" > "$out/stress-$n.json"
done
for size in small large; do
  python3 "$probe/reproduce.py" paired "$out/$size" "${worker[@]}" > "$out/$size.json"
done
```

Only the independent --verify control runs dotnet build, on fresh self-generated inputs, with NuGet sources cleared and artifacts isolated. No output assembly is executed. The scanner does not load MSBuild, restore dependencies, invoke analyzers or run generators. Keep the same trusted local fixture boundary as M3c. This is not a general project loader or a sandbox.

### Supported subset and controls

One .slnx inventory with sibling Name/Name.csproj libraries (ASCII alphanumeric names), top-level .cs files only, Microsoft.NET.Sdk, net10.0, unconditional sibling ProjectReference items and optional Microsoft.AspNetCore.App. The worker loads only System.Runtime, System.ComponentModel and, for the framework reference, DependencyInjection.Abstractions. No general reference-pack resolution, .sln, nested sources, build output folders, packages, conditional items or multi-targeting. Unknown references, cycles, incompatible frameworks and unsupported project elements fail rather than returning a clean report. Flat synthetic fixtures retain the original one-argument protocol.

Domain declares IPriceCatalog, Infrastructure implements it, Application consumes it through constructor injection and Composition registers the services. Both the SDK and the worker accepted the clean solution. Independent edits produced exactly the following errors; restoring each source on the same worker cleared the error.

| Change | Diagnostic | Consumer location |
| --- | --- | --- |
| Register an incompatible implementation | CS0311 | Composition/Registration.cs:12:18 |
| Call a missing catalog member | CS1061 | Application/PriceService.cs:7:51 |
| Make the implementation internal to Infrastructure | CS0122 | Composition/Registration.cs:12:43 |

The SDK control compares IDs, not positions; the worker supplies locations. The accessibility case would be missed by concatenating all projects into one assembly.

### M3d.2 performance

Same Apple Silicon host and SDK, 24 observations per mode per fixture with four starts, shortened lifetime of six, native-only blocks without an idle worker. The native CLI and optional diagnostics run concurrently and finish before stopping the clock. Native exit 3 (no coverage), hashes, issues, warnings, hotspots and gate preserved. No SDK build in timed runs.

| Files across four projects | Native median | Concurrent median | Change | Native / concurrent p95 |
| --- | ---: | ---: | ---: | ---: |
| 4 | 369.00 ms | 369.43 ms | +0.12% | 389.50 / 401.06 ms |
| 200 | 433.59 ms | 439.77 ms | +1.42% | 455.84 / 465.90 ms |

Both median comparisons passed the 3% reference, not a tail guarantee. The larger case adds 196 small record declarations, not 196 extra dependencies. Three isolated 500-request runs on the 200-file fixture reached at most 152.59 MiB worker RSS; median batch time 9.846 s. These are worker peaks, not total memory for native processes plus Roslyn.

A separate reproduce.py endurance run reached 154.97 MiB across 1,537 requests on 200 files, including three retirements at the default 512-request boundary. There were no unexpected diagnostics. Repeat with actual solution sizes before changing the default scanner.

## M3d.3a: optional semantic graph

Use the trusted M3d.2 fixture procedure, with a rebuilt worker in a new private directory. This local Python adapter invokes the verified native CLI through QUALITY_BIN. It does not replace the Rust binary, existing SQLite index or default scanner. The scanner still does not build input projects. The graph is a separate snapshot, not an expansion of the Markdown report.

```bash
export DOTNET_BIN="$(command -v dotnet)" WORKER_DLL="$out/worker/Worker.dll"
python3 "$probe/check_graph.py" "${worker[@]}" --graph
python3 "$probe/semantic.py" scan "$out/small" 2>"$out/path.log" || test $? = 3
run=$(dirname "$(sed -n 's/^Informe: //p' "$out/path.log")")
snapshot="$run/semantic-graph.json"
python3 "$probe/semantic.py" graph consumers IPriceCatalog --snapshot "$snapshot"
python3 "$probe/semantic.py" graph implementations IPriceCatalog --snapshot "$snapshot"
python3 "$probe/semantic.py" graph dependencies PriceService --snapshot "$snapshot"
python3 "$probe/semantic.py" graph impact PriceCatalog --snapshot "$snapshot" --root "$out/small"
python3 "$probe/semantic.py" graph consumers 'Domain::Domain.IPriceCatalog.GetPrice()' --snapshot "$snapshot"
```

SEMANTIC.md points to the run's native report and graph. Missing test coverage still gives exit 3. Inputs must stay immutable. The adapter checks project and source hashes before and after analysis and matches C# file hashes with native output. Queries read the frozen snapshot; passing --root checks current hashes. Use assembly-qualified identifiers for ambiguous names; no fuzzy matches. Direct views show source-backed edges; impact traverses reverse dependencies, also crossing a registration from implementation to service, with cycle protection. Defaults: depth 3, limit 50; maxima 8 and 200. Evidence is project-relative and line based. A missing edge does not prove no consumer exists.

Supported evidence: explicit project references, declared methods, direct interface implementations, constructor parameter types (including primary constructors), resolved ordinary method calls and supported generic DI registrations. Constructor parameters are candidates, not proof of runtime injection. The prototype does not model reflection, virtual dispatch to a particular implementation, arbitrary service factories, all language constructs or external assemblies. Each query reports potential impact only.

For timing, repeat M3d.2 reproduce.py commands with --graph **after** the worker arguments. Paired trials include inventory checks, graph and Markdown writes, and accelerated recycling. The isolated endurance probe measures the Roslyn process, not the Python harness or the native process tree.

A GraphSession may reuse its last semantic response **only** for the same root and identical project, solution and C# content hashes within that worker lifetime. A changed input triggers full semantic analysis. This is not incremental compilation or a disk cache. The native scan always runs. Cache hits count toward retirement. The one-shot scan command never reuses a response across invocations. The graph worker is configured for four logical processors. The endurance probe bypasses reuse; the paired test includes it, with four fresh responses and twenty reuses per fixture. No claim of equal speed on changed inputs.

M3d.3a (4/200 files, 24 samples per mode): 13 edges in both cases. Endurance: 1,537 uncached requests, three retirements, 177.33 MiB peak. Native vs adapter medians: 375.20/393.05 ms and 433.83/454.17 ms (+4.76% and +4.69%). The initial graph experiment missed the +3% budget even with reuse. This is not a default-on feature.

## M3d.3b: diagnostic reconciliation

Rebuild the optional worker as for M3d.3a. Run `python3 "$probe/check_diagnostics.py" "${worker[@]}" --graph` to verify the overlap and edits. A semantic scan now writes diagnostics.json and a single consolidated list in SEMANTIC.md, alongside the unmodified native result.json and SUMMARY.md. Compiler warnings are available only in graph mode. The native gate, exit 3 for incomplete results and hotspot lifecycle are independent. Compiler errors change a successful adapter exit to 1; warnings alone do not. Files are private evidence; diagnostics can contain sensitive identifiers. Do not publish raw reports.

| Native rule | Roslyn warning |
| --- | --- |
| cs/unused-local-variable | CS0219 |
| cs/self-assignment | CS1717 |
| cs/identical-operands | CS1718 |

The allowlist is for co-location, not full rule equivalence. Require an unambiguous one-to-one pair with exact project-relative file, line and start column. Native columns count Unicode scalars; retain Roslyn UTF-16 positions and compute scalar columns from its actual syntax tree. Collapse exact repeats within one engine, but preserve both original records in a match. Keep unmapped, ambiguous or differently located findings separate. Never match on message similarity. Verify with two same-line assignments after an emoji, independent diagnostics, ambiguity and a changed source. Graph and findings share the native run ID.

### Integrated measurements (macOS arm64)

Keep the native process on the calling thread, overlap semantic work in a separate thread and include persistence in the wall clock. Following the M3d.2 paired protocol, 24 observations per mode (four starts and 20 unchanged semantic reuses per fixture) measured 368.81 → 355.82 ms for 4 files and 429.54 → 430.92 ms for 200. The latest session medians fit +3%, but earlier graph-only attempts missed it and the native 4-file series had a 1.19 s outlier. Do not interpret the negative delta as a proven speedup. The four first-request medians were 385.80 and 451.89 ms: startup and changed-input speed remain risks. These are not standalone shell launch timings. With reuse disabled the worker peak was 175.27 MiB over 1,537 requests and three replacements on 200 files. No total-process-tree or large-solution guarantee.

### M3d.4a — fresh processes

With the same trusted environment as M3d.3, run `python3 -S roslyn/launch.py scan ROOT`
from this directory. The native scan now overlaps adapter initialization; Roslyn
still exits before returning. No daemon, persisted cache or change to native gates.
For reproduction, rotate three commands per round: 7ab6ff2 semantic.py scan,
the launcher above, and QUALITY_BIN scan. Time process creation through exit,
verify status and compare both semantic JSON files excluding run IDs.
Cold means fresh processes, not a flushed filesystem cache.

### M3d.4b — local session

Rebuild Worker.cs using build-worker.sh into a fresh directory and update
WORKER_DLL. With the same environment as above, start
`python3 -S roslyn/launch.py session ROOT` (local preview: `quality-semantic session ROOT`).
Type `scan` then Enter, edit the trusted synthetic solution, and type `scan` again.
Each response ends with a status and a private Markdown path. EOF closes the
worker and returns the last scan status (zero for no requests). No network,
background watcher or disk cache. Invalid commands terminate the session.

The topologically sorted ProjectReference graph drives conservative invalidation,
not call edges: even a new overload can change bindings without a previous call
edge. Each request verifies content hashes; only changed or added files need
parsing. Each changed project and all transitive consumers rebind, including
after deletion. A manifest change, reset, failed request or retirement discards
reuse. Only the latest generation is retained between requests. Native analysis
and its gates run in full every time. Do not edit while a scan is running.

From roslyn/, pass the same graph worker command as reproduce.py to
`python3 check_incremental.py`. On macOS run `python3 edit_bench.py incremental`
and `python3 edit_bench.py full` separately, each followed by that command.
These measure inventory through recheck, not native scan or report writing.

### M3d.5a — local mixed Sonar review

Install dotnet-sonarscanner 12.2.0 into a private tool directory on PATH.
Use .NET SDK 10, a trusted checkout, and SONAR_TOKEN_FILE pointing to a
private file for the local sonda-ai-cli project. Run
`bash roslyn/review-dotnet.sh /absolute/dual-scan-export` from here.
The export must have a revision file matching HEAD, src/reports containing
the Rust, Python and web coverage from that revision, and src/web with
tsconfig.app.json and installed dependencies. The script stages the committed
sources in a temporary directory, runs begin/build/end and waits for the gate.
It reads credentials via a private settings file outside the analyzed tree.
WorkerReview.csproj is an analysis-only library, not the runtime build.
Before accepting, verify Roslyn report import and indexed components for
C#, Rust, Python and web; never upload only the C# subset to this key.

### M3d.6b — bounded one-shot

Rebuild Worker.cs and use the matching signed M3d.6 CLI and engine.
Run `python3 -S roslyn/launch.py scan ROOT --bounded --incremental`.
This explicit mode runs the semantic worker first, exits it, then launches
native analysis with at most two isolated parsers. It rechecks inventory
before publishing. Omit --incremental for the full reference. The command
reuses native file facts only. It is not a persistent Roslyn session:
fresh processes avoid retaining decoded JSON while compiling the next
request. Never edit during a scan. An execution failure is not a clean gate.

On graph requests with at least 4,000 source files, reference clones share
syntax without pinning the provider's diagnostic caches. Conservative GC
is local to the worker. The 96 MiB managed heap setting remains unchanged.
Use the existing interactive mode for low-latency work when aggregate RSS
is not constrained. The default parallel path is not covered by the 256
MiB observation. The synthetic matrix uses short paths and small source
files; do not extrapolate to arbitrary project sizes or platforms.

### M3d.7a — Rust supervisor

The preview CLI now owns manifest validation, inventory, process lifetime,
graph publication, diagnostic reconciliation and graph queries. No Python
interpreter is needed for this path. The worker is still .NET 10, not a
Rust reimplementation of Roslyn. Python remains a test oracle.

Use the matching local M3 build described above and a private absolute
QUALITY_HOME with the verified core pack installed. From this directory,
set SDK_DIR, REF_DIR and ASP_REF_DIR to the trusted .NET 10 SDK and the
matching net10.0 reference directories. With dotnet, jq and shasum on PATH:

```sh
bash roslyn/install-local.sh
"$QUALITY_BIN" scan "$ROOT"
"$QUALITY_BIN" relations impact PriceCatalog --root "$ROOT" --snapshot "$RUN/semantic-graph.json"
```

The installer builds only the two reviewed worker source files, never the
target solution. It requires a fresh roslyn directory and records absolute
paths and the worker digest under QUALITY_HOME. This is local trust, not
publisher signing. Keep the SDK, private home and toolchain under the same
trusted account. No downloads or project scripts are needed during a scan.
Rust XML parsing uses roxmltree 0.20.0 (MIT OR Apache-2.0).

Use only the existing explicit .slnx subset: sibling SDK libraries, net10.0,
C# files (also nested since M3d.8), direct ProjectReference items and optional ASP.NET Core
FrameworkReference. No general MSBuild evaluation, NuGet restoration or
dynamic imports. The compiler runs before native parsing, checks the full
project inventory and cannot silently turn failure into a clean result.
The immutable run directory holds SUMMARY.md, SEMANTIC.md, result.json,
semantic-graph.json and diagnostics.json. Native gate and compiler errors
remain distinct. A missing-coverage gate is incomplete even for clean code.
Relations supports consumers, dependencies, implementations and impact.

### M3d.8 — nested source regression checks

Use the standard CLI and a newly built local Roslyn pack. The older Python
solution loader above remains a flat-layout reference, not the standard
runtime. Keep the sibling SDK project layout but place .cs files in real
subdirectories as needed. Project names and project references retain the
M3d.7 limits. The Rust loader rejects symlinks, nested projects, generated
bin/obj, .git in project folders and project-local props/targets rather than
guessing their compilation semantics. Use clean trusted synthetic trees.
This is not full MSBuild, NuGet or ASP.NET application support.

The developer harness uses macOS libproc and Python, **not** on the user
scan path. Supply absolute native binaries in REFERENCE_BIN (M3d.7) and
QUALITY_BIN (current), plus REFERENCE_HOME and CANDIDATE_HOME pointing to
private templates containing just trusted packs and corresponding roslyn
directories. From this directory, with the local .NET 10 SDK on PATH:

    python3 roslyn/check_nested.py
    QUOTES=256 python3 roslyn/regression.py
    QUOTES=1000 python3 roslyn/regression.py

The first checks cold vs reused state for six steps including duplicated
filenames, a deleted and restored source and exact CS1061 paths. Offline
SDK builds operate only on generated copies. The paired runs alternate
order, change 5% of quotes plus an API call, and require equal native
fields, diagnostics and graph except run IDs. Missing test coverage must
remain exit 3. Any slower candidate median (cold or edit), peak sampled
RSS >=256 MiB, missing compiler transition, or mismatched result fails.
Run on an idle machine, without coverage instrumentation for timings.
This measures process start through exit, not installation or OS cold disk.

### M3d.9 — classic solutions and mixed workspaces

Use `quality scan ROOT` from the directory containing the solution. The
Rust coordinator accepts conventional Visual Studio format 12.00 C# project
declarations (including Windows separators and solution folders) or .slnx
projects with one virtual folder level. Supported physical paths are
Name/Name.csproj, src/Name/Name.csproj and tests/Name/Name.csproj. Dotted
names and cross-folder references are supported. Paths must stay within
the solution and resolve to declared projects. Graph and compiler evidence
use the full path from ROOT. Symbol identities remain assembly-based.

The .NET 10 semantic subset still requires simple SDK libraries without
custom build evaluation. A tests directory does not imply test execution.
A package declaration is not a resolved assembly. Do not interpret metadata
as a successful build, dependency audit or full ASP.NET/EF analysis.

If solution loading fails, the default scan keeps native findings, marks
the run incomplete and writes DOTNET.md and dotnet.json next to SUMMARY.md.
The inventory describes visible source files, projects, declared targets,
SDKs, direct package and project reference counts, EF Core declarations,
custom Compile items, shared props/targets and C# omissions. It does not
follow symlinks, execute scripts or restore dependencies. Hidden, ignored,
unreadable, malformed and oversized manifests can limit this inventory.
Open the warnings for skip reasons. Keep paths and findings private.
No semantic graph is claimed for this case. Use `--semantic` to require
the semantic subset explicitly and stop on unsupported inputs. Missing
or corrupt required tooling and worker failures are not successful runs.

The CLI automatically selects per-file storage for incomplete solution
layouts. A large packed snapshot may otherwise hit the 16 MiB generation
limit and cause repeated work. The same verified engine, identities, lock
and full cross-file passes apply. Expect more private disk space and files;
the benefit depends on the size and churn of the workspace. Previously
supported solutions keep their packed cache. No tuning flags are needed.

### Resident compiler inputs (M3d.11)

The preview holds trusted framework reference streams for one worker
session. Do not replace installed references while it runs. Projects
with at least 512 files reconstruct source text from the immutable syntax
root rather than retaining both forms. This changes neither the set of
files nor the diagnostics requested. There is no additional scan flag.

Run the existing paired macOS regression with both
`QUOTES=256` and `QUOTES=512` using separately provisioned baseline and
candidate homes. Compare complete artifacts, including diagnostics after
an edit and its repair, graph and inventory. A timing miss is a failed
performance check even when parity holds. The private experiment with
resolved external assemblies and per-tree graph collection is **not**
a supported project loader. The normal scanner must still report
unsupported inputs as incomplete.

### Reconstructed solution snapshots (M3d.12, local preview)

The standard `quality scan ROOT` can attach partial Roslyn evidence when
a solution is outside the regular loader and its input snapshot was
provisioned in the trusted, private scanner home. It never accepts
configuration from a project folder, restores packages, runs project
targets or loads generators. No network connection or Python is needed
for scanning. Strict `--semantic` still requires a fully supported project.

The local file is `$QUALITY_HOME/snapshots/<key>.json`, keyed by lowercase
SHA-256 of the UTF-8 canonical absolute root string. Only the operator
provisions this file. Never install an unreviewed manifest. Use absolute
paths to immutable local inputs; the worker reads those paths. Schema:

- `root`: canonical root; `files`: map of absolute input paths to lowercase
  SHA-256, including all solution/project files, props, targets, C# sources,
  linked and generated sources and resolved reference assemblies.
- `projects`: ordered records with string `Name`, absolute `Folder`,
  `Language` ("12" or "14"), booleans `Exe` and `Nullable`, arrays
  `Defines`, `NoWarn`, `References` and `Sources`. The last two hold
  absolute paths. Preserve compiler input order. See the synthetic
  [check](roslyn/check_snapshot.py) for a minimal example.

Run that check with an isolated provisioned `QUALITY_HOME` and release
`QUALITY_BIN`. It expects a compiler error, then a verified cache hit,
then rejection after editing a pinned source. A mismatch requires a
fresh trusted export; move the old manifest outside the catalog for the
native fallback. Cache entries under `snapshot-cache` contain sensitive
data and are never shared. A manifest without an output graph remains pinned.

The scan runs sequentially with native analysis. Each batch binds against
all project sources and references but only walks its assigned trees.
Reports link separate diagnostics and graph streams. They count events,
not unique issues; metadata-only dependencies do not preserve all source
edges. This does not certify MSBuild parity, assembly diagnostics, source
encoding, generator completeness or quality gate success. Exit 3 remains
incomplete; rejected snapshots return an operational error (2).

### Project graph invalidation (M3d.13)

For a trusted incremental export, add an `outputs` array in project order.
Each entry is the absolute path of the pinned project reference DLL
already in `files` and in consumers' `References`, or null for a project
with no consumers. Every project must have a pinned `Folder/Name.csproj`.
The scanner checks direct XML references against the supplied graph;
cycles, unknown targets and incomplete exports are rejected. The normal
scan command is unchanged. See [synthetic check](roslyn/check_dependencies.py).

The initial source hashes identify the baseline, not a moving lockfile.
Existing in-root C# inputs may change (membership rules below). Projects owning
a changed file and all transitive dependents are invalidated. New metadata
is emitted locally without running the project. A failed metadata emit
is an error, not permission to silently reuse a stale assembly. Every
changed project binds all its files: the observed call graph alone cannot
rule out new overloads or partial-type collisions. Reverting edits may
reuse previously verified generations. The report lists reuse counts and
`quality.snapshot.counts.rebuilt` gives zero-based manifest positions.

Changing project structure, generated inputs, build options or dependencies
requires another trusted export. If a change requires a generator, regenerate
externally and re-export before relying on those findings. The worker does
not run generators or infer evaluated build settings. Cache generations
remain local and may grow with distinct edits. This preview does not turn a
partial result into a passing quality gate.

### Automatic inventory changes (M3d.14)

Run the same `quality scan ROOT` with the trusted graph. Open
`SUMMARY.md` and its local `changes.json` link. The journal lists current
project paths and relative added, removed, modified and renamed paths.
It compares with the last reported inventory for this root, initially
the pinned export. A rename is a unique removed/added pair sharing a
file extension and identical content; ambiguous or edited moves appear
as removals and additions. Cache decisions always compare with the
trusted export, not this journal. Keep `snapshot-history` private.

For unambiguous SDK C# projects, the loader reconciles ordinary in-root
`.cs` additions, removals and moves without editing the export. It preserves
the ordering of retained files and appends new paths in sorted order.
Membership contributes to cache identity even if content did not change.
The native scanner retains its own inventory. Native-only files under
`bin` or `obj` do not become compiler sources through discovery.

Changed projects, solutions and shared build files are reported but not
implicitly trusted. If a source belongs to multiple projects, is linked,
has no clear owner or uses unsupported compile rules, the loader may also
require a new export. When `refresh_required` is true, the report is
native-only without a stale graph. Restore the pinned structure or
provision updated, reviewed compiler inputs. Legacy exports without
`outputs` remain locked. No MSBuild evaluation, generator or project
execution is performed. See [synthetic controls](roslyn/check_discovery.py).

### New offline libraries (M3d.15)

Run the usual `quality scan ROOT` again after adding an independent
library **outside** the exported project folders. No switch or manifest
edit is needed. In a graph-enabled workspace with the installed .NET 10
reference DLLs already pinned, the following example and at least one
ordinary C# source in the new directory qualify:

```xml
<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <TargetFramework>net10.0</TargetFramework>
    <Nullable>enable</Nullable>
  </PropertyGroup>
</Project>
```

Check the project and rebuild counts in SUMMARY.md, the paths and
`refresh_required` in changes.json, and the separate snapshot streams.
The loader uses the local reference pack, C# 14, Debug symbols and
optional nullable enable/disable. It does not run build scripts or fetch
packages. Automatic membership is reconstructed on every scan. Cache
identity includes the effective project, references, sources and edits;
the new cache schema requires a one-time cold scan.

This is a partial compiler view, not a restored build. Enabled implicit
usings, custom items, project or package references, shared build files,
nested projects, changed solutions and edits to exported projects still
require reviewed inputs. Do not remove real dependencies or change a
project just to qualify. Keep the original solution intact; a refresh
request means native results only.

### Offline reference binding (M3d.16)

For new M3d.15 libraries the following references are now supported.
Run the same `quality scan ROOT`; no online restore or new switch is
required. A consumer can reference another newly discovered library:

```xml
<ItemGroup>
  <ProjectReference Include="../Producer/Producer.csproj" />
</ItemGroup>
```

The producer can itself use a pinned package:

```xml
<ItemGroup>
  <PackageReference Include="Example" Version="1.2.3" />
</ItemGroup>
```

The trusted manifest's `files` must include reviewed, external
`project.assets.json` files and the SHA-256 of every required compile
DLL. Use the actual absolute paths from the approved offline restore,
not repository-supplied assets. The resolver follows exact net10.0
dependency versions within each assets file, up to 32 levels, and only
accepts unambiguous lib/ref DLLs from a single package folder per file.
It does not execute package code, build targets or analyzers. No generic
NuGet version selection, feed access or runtime-asset inference occurs.

Metadata emitted from current producer sources is bound before consumer
analysis. A public API edit invalidates downstream results. Check
SUMMARY.md, changes.json and the ordered diagnostic and graph streams.
A cycle, missing pin, conflicting assembly, unsupported build asset,
conditional item or unverified reference requires reviewed inputs.
New links into the original mixed-target export, edits to that export
and solution changes are not inferred. Failed metadata emission aborts
the semantic scan; never substitute a stale cached assembly.

### Mixed .NET 8 and 10 references (M3d.17)

With the graph-enabled export, run `quality scan ROOT` as usual. In
`SUMMARY.md` and `result.json` check
`quality.snapshot.counts.inferred_references`: this counts missing project
output references reconstructed from the original hash-checked XML,
not all graph relations. The producer output, package and framework inputs
must still be trusted and hash-pinned. No project, manifest or solution
is rewritten. Unsupported inferred edges fail closed.

For simple exported projects, a direct unconditional ProjectReference
may be recovered for net8.0 → net8.0, net10.0 → net10.0 or a net10.0
consumer → net8.0 producer. A net8.0 consumer cannot use a net10.0
producer. Conditional or multiple target declarations are not inferred.

New sibling libraries can also use net8.0 with C# 12 and net10.0 with
C# 14. Pin every DLL in exactly one external Microsoft.NETCore.App.Ref
8.x reference directory under ref/net8.0 when using .NET 8. Keep the
matching external restore assets in the manifest for each target. Package
closures are resolved again for the consumer target rather than copying
the producer's framework DLLs. Missing evidence requests a refresh.
The restrictions on new links into the original export, generator
inputs, implicit usings, structural changes and build equivalence remain.

### Automatic workspace selection (M3d.18)

Run `quality scan ROOT` on the solution directory. No checkout-specific
registration or flag is needed for the following partial Roslyn paths.
Read SUMMARY.md and `quality.snapshot.counts.origin` in result.json.

- `registered`: the existing root-specific local export takes precedence.
- `local-profile`: an unregistered checkout exactly matched one previously
  trusted graph in the scanner home's private snapshots directory. Initial
  recognition compares all tracked C# and project, solution and shared
  build paths and digests, not repository names. The scanner remaps local
  paths in memory, revalidates external inputs and records the export
  identity under snapshot-bindings. Later source edits use incremental
  project invalidation. Duplicate matches and revoked bindings fail closed.
  Preserve the trusted catalog and referenced files when upgrading. Never
  install a manifest supplied by the repository being analyzed.
- `installed-sdk`: for simple sibling libraries the scanner can use the
  installed Roslyn pack and .NET 10 references or a single compatible
  Microsoft.NETCore.App.Ref 8.0.x pack in the local NuGet cache. Standard
  implicit usings are synthesized privately under snapshot-generated,
  never in the checkout. If packages are needed, the scanner checks each
  consuming project's existing obj/project.assets.json, project ownership,
  exact target and supported DLL closure within NUGET_PACKAGES (default
  ~/.nuget/packages). Local files are hashed for cache integrity, not
  authenticated as publisher-signed content. Use a trusted cache.

These earlier paths do not run MSBuild or arbitrary source generators. Missing
assets, unsupported custom items or mixed configurations may leave only
native evidence. A fresh machine without a matching profile is not
equivalent to an installation with reviewed build artifacts. Do not
interpret an absent snapshot or a partial scan as a passing semantic gate.

### Offline bootstrap (M3d.19)

With the trusted .NET 10 SDK worker installed, run `quality scan PATH`.
After registered and exact local profiles, the scanner considers offline
reconstruction for multi-project SDK solutions with package dependencies,
missing assets and project references. The report identifies this path as
`offline-restore`. Use a trusted local filesystem for the scanner home,
SDK and NuGet package cache (NUGET_PACKAGES or ~/.nuget/packages), outside
the target. Provision the complete package closure first. For .NET 8 this
slice uses reference packs 8.0.26 and its hash-pinned regex generator;
run install-local.sh with that cache available to include the generator.

Only scanner-authored synthetic projects and solution are passed to SDK
MSBuild Restore. They contain numeric project names, literal package IDs,
versions, SDK kind, target and validated edges. Package sources are cleared,
the sole source is an empty local directory and audit is disabled. No
checkout targets, scripts or repository generators are run. Only metadata
from restored compile assets and the installed framework is used. Generated
inputs and hashes stay in the private scanner home under offline-inputs;
project results and emitted reference assemblies live in snapshot-cache.
Use a new scanner home to refresh after replacing a package in place.

Absent dependencies or a failed reconstruction can stop the scan (exit 2).
Unsupported layouts may provide only native evidence. A reconstructed
snapshot is partial (exit 3), not proof of evaluated build equivalence.
Run check_bootstrap.py with QUALITY_BIN and a disposable QUALITY_HOME
containing the installed worker and native pack to exercise the offline path.

### Bounded cold-start reuse (M3d.20)

No new switch. Reinstall the local worker in a fresh scanner home with
install-local.sh to enable the series protocol. Older receipts without
the capability use the one-shot path. Within a scan the Rust supervisor
can reuse one process for small requests (at most 48 sources, 1 MiB of
source, 512 references). Each request gets a new compilation, metadata
handles, diagnostics and graph. Only the runtime is reused. The worker
publishes a closed reply via atomic rename in private scratch space. On
failure or timeout the scan fails rather than publishing partial rows.

Retire after 16 requests, after a working-set sample over 175 MiB, before
larger work or on exit. These are recycling heuristics, not an RSS cap.
Use check_series.py with a disposable QUALITY_HOME and QUALITY_BIN to
compare fresh enabled and legacy-capability scans across the recycle
boundary. Cold benchmarks start with empty scanner caches but keep the
same installed SDK and local NuGet packages, without flushing OS caches.

### Native C# cold scans (M3d.21)

Rebuild the engine and its paired CLI using the local M3a builder above,
then install the new pack and matching worker in a fresh private home.
Run the normal `quality scan PATH` command. There is no fast-mode flag.
The native engine shares immutable syntax and control-flow inputs within
one file model. A path check, for instance, cannot suppress a different
rule by sharing its validation result. Candidate field sites are indexed
within a class. None of these indexes survive into a different analysis.
The sandbox, worker count, active rules, partial status and separate graph
are unchanged.

For a cold comparison use a fresh scanner home per run with only installed
packs and worker, the same source revision, SDK and trusted NuGet cache.
Time startup through exit and sample the process tree, not only the CLI.
Compare ordered snapshot streams and native results with the prior build.

### Compact platform declarations (M3d.22)

Rebuild and install the paired binaries as above. No new switch or
runtime dependency. Native workers now store immutable platform
interfaces, members, parameters and tags in exact-length slices. The
embedded .NET 8 catalog is the same; this does not extend it to .NET 10.
Measure native and semantic phases separately **and** report the maximum
across the entire process tree. Reducing a native peak need not reduce
the total peak when the later Roslyn compilation dominates.

For offline reconstruction, reconcile each declared ProjectReference
with a known project and verify the generated reference assembly digest
against its producing cache entry. Compare the compiler input list with
the actual source inventory, not only the native omissions in dotnet.json.
A path absent from native analysis may still be present in Roslyn. A
matched NuGet directory, zero per-tree errors or equal ordered graph
streams alone cannot establish equivalence with a real build.

### Roslyn reference residency (M3d.23)

Install the updated worker in a fresh private home using the existing
procedure. Scans still use the same CLI and local trust checks. The PE
reader retains lazy access and a read-only file handle per assembly,
without a second managed stream buffer (FileStream bufferSize 1).
No assembly or tree is removed. The worker digest participates in the
snapshot identity, so expect a semantic rebuild when upgrading.

Run check_snapshot.py with QUALITY_BIN and QUALITY_HOME configured
as above. It tests cold/warm diagnostics, changes a disposable copy of
a reference assembly, requires rejection, restores it and checks the
ordered diagnostic and graph bytes. Never change the SDK reference itself.

The 256 MiB budget applies to sampled aggregate process-tree RSS on
the local acceptance fixture. It is not an operating-system limit or a
guarantee for other projects. The 230 MiB stretch goal remains open.

### M3p.3 — cold batch execution

The snapshot-only worker disables tiered compilation. M3p.6 restored
152-tree ranges for projects over 200 sources. The intermediate 208-tree
optimization saved a full reparse but repeatedly hit the preventive stop. Keep sequential dispatch, all diagnostics, original input order,
heap limits and end-of-scan verification. This does not alter the separate
solution worker. A 304-tree experiment hit the harness stop at 254.11 MiB;
it was rejected. A balanced-range trial took 33.608/34.715/35.027 seconds
and missed the strict target. Use three independent homes without a prior
profile, preserve both ordered semantic streams and sample the process tree.

### M3q.1 — per-batch Roslyn timings

With a rebuilt local worker, QUALITY_TIMINGS=1 emits roslyn_us lines
on stderr. Each successful analysis batch reports aggregate microseconds:
request/source reading, parsing, compilation setup (including reference
opening), semantic model and diagnostics, graph traversal. Lazy work is
charged where invoked. These counters are nested in snapshot.execute;
they exclude startup, output serialization, regex and metadata-only
requests. They are not persisted in the diagnostic or graph streams.
Old workers and cache hits do not provide samples.

### M3q compilation lifetime experiment

On an isolated build of 7e642df4, replace only the snapshot evaluation
width with `p.sources.len().max(1)` to bind each project once across
all its trees. Retain the same request, graph, diagnostics and reference
ordering. Use a fresh home and sample the complete process group with
the preventive 254 MiB stop enabled. Never use a partial report as a
latency or parity result. The large-project control was stopped at
254.11 MiB after 17.528 s. Keep bounded batches (152 above 200, otherwise
200); share process startup, not compilations, between small requests.
This tests one full-project lifetime, not every possible reuse strategy.

Small-project series publish the complete pending response before the
supervisor reaps the worker. After startup, retire also when one more
observed positive RSS delta would cross 175 MiB. A falling RSS never
offsets the absolute trigger. The 16-request maximum still applies.
Neither trigger bounds transient memory inside one request.

### M3q metadata controls

Resolve DI registrations first. For other bound calls, check the same
source-location predicate used for edges before asking Roslyn for a
caller. A reduced extension method is tested against its original
method. No filtering of compilation references, diagnostics or trees.
Keep lazy, request-owned PE streams and preserve reference order.

Rejected alternatives: materializing references plus a symbol display
cache took 35.948 s. Without that cache, materialization still took
36.302 s (212 ms setup vs 178 ms baseline, single samples). Neither
justifies retained allocations. Collecting the graph first produced
1,147 diagnostics but failed ordered comparison after path normalization.
Never use counts alone as the acceptance signal.

Run check_graph.py with the installed local-m3 CLI and worker as in
M3d.3a. The legacy adapter now writes into the temporary fixture
workspace outside the input, not over the CLI's semantic-graph.json.
Also run check_dependencies.py and check_series.py with the same
QUALITY_BIN and private QUALITY_HOME.

### Same-request metadata for bounded producers

When a changed project supplies references, Rust requests a companion
only for a complete range. Small series requests may emit reference.dll
in the private worker scratch directory after diagnostics and graph
collection, from the same compilation. No input chooses the output path.
The worker closes both artifacts before signaling completion. The parent
checks request intent and size, moves the companion into the unpublished
entry and hashes it as before. An emission failure aborts publication.
No compilation survives the request. One-shot and older workers without
a companion keep the separate metadata request. The legacy series
receipt and the standard scanner command do not change.

Use check_dependencies.py to exercise producer edits, consumer changes,
broken emission and recovery, and check_series.py for legacy comparison.
