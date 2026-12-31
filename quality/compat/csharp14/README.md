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
