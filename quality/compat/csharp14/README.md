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
