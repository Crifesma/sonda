# Quality | AI-first CLI — HU-SONDA-004

Experimental downstream CLI on Sonda v0.4.1. The original Rust workspace and server remain independent. This directory is a standalone Cargo workspace: its dependency choices and release cadence must not change the upstream scanner.

## Milestone contract

1. Preserve upstream history and prepare an isolated fork branch.
2. Run an explicitly provisioned local Sonda engine without uploading. Stream a compact Spanish Markdown result to stdout and retain private per-run reports outside source control. A warning or missing coverage of requested code must not silently become a clean bill of health.
3. Offer a separate local SQLite relationship index with evidence and bounded, cycle-safe navigation. No full graph in the default report. Indexing is optional and cannot affect the quality gate.
4. Reproduce local self-analysis against a fixed revision with Sonda and optionally a separately authorized SonarQube project. Keep reports, server configuration and credentials out of Git.

Future work: signed on-demand packs with explicit installation consent; dedicated C#, React, Vue, markup and style checks; distribution and explicit, authenticated publication. Never treat a parser recognizing an extension as full framework support.

## Boundaries and verification

Only synthetic fixtures or the fork itself for initial verification. No automatic downloads by scan, cloud publication, or repository-provided build steps. Local reports may contain sensitive paths or findings: restrict access and review before sharing with an agent. Compare the same revision, record exclusions and distinguish tool failure, incomplete results and failed gates. Do not sum findings across engines or equate their rule sets. Keep the upstream licenses and notices.
