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
