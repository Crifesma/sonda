# C# 14 compatibility probe — HU-SONDA-004 / M3

Run from the repository root with Bash, jq, a preinstalled .NET 10 SDK, the verified Sonda 0.4.1 binary, and an isolated QUALITY_HOME already provisioned with that same engine. Set absolute paths for SONDA_BIN, QUALITY_BIN, QUALITY_HOME, SDK_DIR (the SDK version folder), and REF_DIR (the Microsoft.NETCore.App.Ref package's ref/net10.0 directory). No package restore, source download, cloud, runtime execution of compiled fixtures, or corporate projects are required.

```bash
bash quality/compat/csharp14/check.sh "$(mktemp -d)"
```

The harness creates a private evidence folder, runs Roslyn directly with nullable checks and warnings as errors, and compares compiler language modes 13.0 and 14.0 under the **same** SDK. It scans only each one-file input directory. Check results.jsonl and the separate compiler logs, Markdown, engine and CLI JSON. Failure to compile valid C# 14, unexpected C# 13 diagnostics, lost warnings, missing files, mismatched issues or failure to mark parser warnings incomplete fails the probe. A future parser improvement may legitimately remove a warning; compare against the baseline below.

## Observed baseline

macOS arm64, SDK 10.0.203, reference assemblies 10.0.7, Roslyn 5.3.0-2.26219.105, local Sonda 0.4.1 and quality 0.1.0 before M1/M2 changes.

| Case | C# 13 | C# 14 | Sonda syntax warning | Engine / CLI exits |
| --- | --- | --- | --- | --- |
| Classic extension method | Accepted | Accepted | None | 0 / 0 |
| Extension block and property | CS1513, CS1022 | Accepted | Line 5 | 0 / 3 |
| Field-backed property | CS9260 | Accepted | None | 0 / 0 |
| Null-conditional assignment | CS9260 | Accepted | Line 5 | 0 / 3 |

All four engine reports indexed one C# file each, with zero issues and passing engine gates. Two still had syntax warnings. The CLI correctly reported incomplete results for those cases. No warning on the field keyword does **not** prove semantic support for synthesized backing fields. These are language probes, not a project-level SDK build, a framework compatibility claim or a SonarQube comparison. M3 remains open.
