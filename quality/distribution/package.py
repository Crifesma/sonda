#!/usr/bin/env python3
"""Build a same-host, directory-based Sonda offline release package."""

from __future__ import annotations

import argparse
import hashlib
import os
import platform
import re
import shutil
import subprocess
from pathlib import Path


INSTALLERS = ("install.sh", "install.ps1")
SUPPORTED_TARGETS = {
    "macos-aarch64",
    "linux-aarch64",
    "linux-x86_64",
    "windows-x86_64",
}



def fail(message: str) -> None:
    raise SystemExit(f"error: {message}")


def target_for_host() -> str:
    system = platform.system().lower()
    os_name = {"darwin": "macos", "linux": "linux", "windows": "windows"}.get(system)
    machine = platform.machine().lower()
    arch = {
        "amd64": "x86_64",
        "x86_64": "x86_64",
        "arm64": "aarch64",
        "aarch64": "aarch64",
    }.get(machine)
    if os_name is None or arch is None:
        fail(f"unsupported host: {system}-{machine}")
    target = f"{os_name}-{arch}"
    if target not in SUPPORTED_TARGETS:
        fail(f"no signed engine is pinned for {target}")
    return target


def regular_file(path: Path, label: str) -> Path:
    absolute = path.expanduser().absolute()
    if absolute.is_symlink() or not absolute.is_file():
        fail(f"{label} must be a regular, non-symlink file: {absolute}")
    return absolute


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def run_checked(command: list[str], *, env: dict[str, str] | None = None) -> str:
    try:
        result = subprocess.run(
            command,
            check=True,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            env=env,
        )
    except (OSError, subprocess.CalledProcessError) as error:
        detail = getattr(error, "stdout", "") or str(error)
        fail(f"release preflight failed: {detail.strip()}")
    return result.stdout


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--quality", required=True, type=Path, help="native quality CLI executable")
    parser.add_argument("--engine", required=True, type=Path, help="same-host engine binary")
    parser.add_argument("--out", required=True, type=Path, help="new package directory (must not exist)")
    parser.add_argument("--pin", required=True, type=Path, help="new external SHA-256 pin file (must not exist)")
    args = parser.parse_args()

    target = target_for_host()
    cli_source = regular_file(args.quality, "quality CLI")
    engine_source = regular_file(args.engine, "engine")
    output_parent = args.out.expanduser().absolute().parent.resolve()
    output = output_parent / args.out.name
    pin_parent = args.pin.expanduser().absolute().parent.resolve()
    pin = pin_parent / args.pin.name
    if not output_parent.is_dir() or not pin_parent.is_dir():
        fail("package and pin parent directories must already exist")
    if output.exists() or output.is_symlink():
        fail(f"refusing to overwrite package directory: {output}")
    if pin.exists() or pin.is_symlink():
        fail(f"refusing to overwrite pin file: {pin}")
    try:
        pin.relative_to(output)
    except ValueError:
        pass
    else:
        fail("the trusted pin must be stored outside the package directory")

    write_package(cli_source,engine_source,output,pin,target)


def write_package(cli_source: Path, engine_source: Path, output: Path, pin: Path, target: str) -> None:
    output_parent = output.parent
    version_output = run_checked([str(cli_source), "--version"])
    version_match = re.search(r"\bquality\s+(\d+\.\d+\.\d+)\b", version_output)
    if not version_match:
        fail("cannot read a semantic version from the quality CLI")
    cli_version = version_match.group(1)

    # Existing packs preflight verifies the engine against the catalog signed
    # by the release CLI. It is read-only and uses a nonexistent isolated home.
    cli_home = output_parent / f".sonda-m4-preflight-{os.getpid()}"
    environment = os.environ.copy()
    environment["QUALITY_HOME"] = str(cli_home)
    plan = run_checked(
        [str(cli_source), "packs", "plan", "core", "--from", str(engine_source)],
        env=environment,
    )
    if target not in plan:
        fail(f"quality CLI preflight did not report the detected target {target}")
    engine_match = re.search(r"Motor compartido Sonda\s+([^\s·]+)", plan)
    plan_match = re.search(r"(?m)^Plan: ([0-9a-f]{64})$", plan)
    if not engine_match or not plan_match:
        fail("quality CLI did not return a valid signed-pack plan")
    engine_version = engine_match.group(1)

    cli_name = "quality.exe" if target.startswith("windows-") else "quality"
    engine_name = "engine.exe" if target.startswith("windows-") else "engine"
    output.mkdir(mode=0o700)
    cli_destination = output / cli_name
    engine_destination = output / engine_name
    shutil.copy2(cli_source, cli_destination)
    shutil.copy2(engine_source, engine_destination)
    if not target.startswith("windows-"):
        cli_destination.chmod(0o700)
        engine_destination.chmod(0o700)

    release = output / "release.ini"
    release.write_text(
        "\n".join(
            (
                "schema=1",
                f"target={target}",
                f"cli_version={cli_version}",
                f"engine_version={engine_version}",
                f"cli_name={cli_name}",
                f"engine_name={engine_name}",
                "",
            )
        ),
        encoding="utf-8",
    )
    source_dir = Path(__file__).resolve().parent
    for script in INSTALLERS:
        source = regular_file(source_dir / script, f"installer {script}")
        shutil.copy2(source, output / script)
    install_sh = output / INSTALLERS[0]
    install_sh.chmod(0o700)

    pinned_names = ("release.ini", cli_name, engine_name, *INSTALLERS)
    pin_text = "".join(f"{sha256(output / name)}  {name}\n" for name in pinned_names)
    # Exclusive creation guarantees the external pin is never replaced.
    descriptor = os.open(pin, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    with os.fdopen(descriptor, "w", encoding="ascii", newline="\n") as stream:
        stream.write(pin_text)
        stream.flush()
        os.fsync(stream.fileno())

    print(f"Package: {output}")
    print(f"Target: {target}")
    print(f"External pin: {pin}")
    print("The pin is only trustworthy when delivered through an independent trusted channel.")


if __name__ == "__main__":
    main()
