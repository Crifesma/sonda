# HU-SONDA-004 M4 offline distribution prototype

This directory contains a same-host packager and offline installers for a
directory-based release package. It does not build the CLI or engine, publish a
release, fetch files, or alter the product workspace. The supported catalog
targets are `macos-aarch64`, `linux-aarch64`, `linux-x86_64`, and
`windows-x86_64`; the existing signed catalog has no macOS x86_64 or Windows
ARM64 asset.

## Trust boundary

The packager requires the native `quality` executable and matching engine to
already exist. Before creating output it runs `quality packs plan core --from
ENGINE`, which checks the engine against the catalog signature and exact
platform, size, and SHA-256 embedded in that executable. It then writes a
five-entry SHA-256 pin for the release metadata, both binaries, and both
installer scripts. The pin is a separate output and the installers refuse a
pin located inside the package.

The pin is **not signed**. The operator must deliver it to the recipient using
an independent trusted channel and authenticate the installer code as part of
that channel. A checksum cannot establish who created either the pin or the
installer. The repository's existing M2 catalog is explicitly a local preview
catalog, not a production signing identity; this prototype does not add key
management or a rolling catalog.

## Build a package from already-built artifacts

Run on the host OS/architecture that the package targets. The output directory
and external pin path must not already exist; their parent directories must
exist. Python 3 standard library is used only by the packager.

```sh
python3 distribution/package.py \
  --quality /absolute/path/to/quality \
  --engine /absolute/path/to/sonda-engine \
  --out /absolute/path/to/new-release-directory \
  --pin /absolute/path/to/release.pin
```

The package is a directory, not an archive. Copy it intact and transfer
`release.pin` separately over the trusted channel. Do not put the pin back into
the package. Packaging is same-host: the native CLI and signed pack plan must
run on the target host, so a release matrix needs one native packaging pass per
supported target.

## Install offline

The destination must not exist; its parent must already exist. The installer
hash-checks every package file against the externally supplied pin, detects
the current OS/architecture, rejects a mismatched target, prints the existing
Spanish signed-pack plan, and asks for explicit consent. Only after consent it
copies the CLI to `DESTINATION/bin` and calls the existing `quality packs
install ... --from ... --plan ... --confirm` flow with `QUALITY_HOME` isolated
under `DESTINATION/data`. It does not write to PATH or replace an existing
installation. If the signed pack install fails after consent, a partial new
destination can remain; inspect it before retrying.

macOS/Linux:

```sh
./install.sh --pin /absolute/path/to/release.pin \
  --destination /absolute/path/to/new-install \
  --pack core --pack web
```

Windows PowerShell:

```powershell
./install.ps1 -Pin C:\trusted\release.pin `
  -Destination C:\tools\sonda-preview `
  -Pack core,web
```

The `--pack` / `-Pack` values are `core`, `csharp`, `web`, `react`, or `vue`.
With no pack argument only `core` is installed. Existing catalog dependency
resolution (for example React/Vue adding `web`) remains owned by the CLI.

## Synthetic test and clean-host integration

The local harness creates only synthetic fake binaries and temporary output
under this directory, then checks packaging, external-pin enforcement, tamper
rejection, no-overwrite behavior, consent cancellation, and invocation of the
existing signed-pack command contract:

```sh
bash distribution/test.sh
```

This is not a clean-host release test. No production package is published
by this prototype. On each clean supported host, an integration owner should
use that host's native release binaries, distribute the pin independently,
install into a fresh disposable destination, and verify `quality packs list`
and a synthetic scan. Windows installer execution and clean Linux/Windows
release validation remain unmeasured here. The engine's separate worker
compatibility and full M4 acceptance also remain outside this artifact.

## Delivery checklist
From a trusted build host use a separate private directory. Verify CLI
provenance before packaging. The development local-m3 catalog only pins
macOS ARM64. The standard catalog targets listed above do not establish
feature parity. Never substitute a different engine or disable sandboxing.
Keep the release immutable during installation. For future web delivery,
list revision, target, byte counts, license and prerequisites, distribute
the checksum manifest independently, and authenticate the installer
**before** launching it. No network or hosting is required at install time.
This does not distribute Roslyn, .NET SDKs or a NuGet cache.

## Guía para usuarios y agentes
1. Confirma la plataforma. Usa un directorio privado y un manifiesto
   recibido por un canal de confianza independiente. No ejecutes scripts
   del paquete hasta verificar sus huellas. En macOS, desde el paquete:
   `shasum -a 256 -c /ruta/externa/release.pin`. En Linux usa
   `sha256sum -c`. En Windows compara los cinco valores de
   `Get-FileHash -Algorithm SHA256` con el manifiesto externo.
2. Ejecuta el instalador anterior con los paquetes solicitados. Explica
   origen, tamaño, licencia y destino al usuario. No confirmes sin permiso.
   React y Vue activan también web. Si cancelas no se crea el destino.
3. En macOS o Linux usa `export QUALITY_HOME="/ruta/instalada/data"`
   y `"/ruta/instalada/bin/quality" scan /ruta/proyecto --pack react --graph`.
   En Windows define `$env:QUALITY_HOME` con la ruta absoluta de data y
   ejecuta el binario de bin. Si el aislamiento falla, detente.
4. Revisa SUMMARY.md y la salida de packs list. No publiques los informes
   ni interpretes un resultado incompleto como aprobación.
