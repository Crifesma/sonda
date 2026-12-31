"""Synthetic native session matrix. Run with trusted local M3 binaries only."""
import json
import os
import shutil
import subprocess
import tempfile
from pathlib import Path
from time import perf_counter

import fixture
from evaluate import fields

SIZES = (1000, 5000, 10000)
RATES = (1, 5, 20)


def edit(paths, count, revision):
    for path in paths[:count]:
        path.write_text(f"namespace {path.parent.name};\n\npublic sealed record "
                        f"{path.stem}(decimal Value{revision});\n", encoding="utf8")


def report(line, size):
    path = Path(line.removeprefix("Informe: ").strip())
    data = json.loads(path.with_name("result.json").read_bytes())
    if len(data["files"]) != size or data["warnings"]:
        raise ValueError("Incomplete inventory")
    return fields(data)


def complete(root, size):
    start = perf_counter()
    run = subprocess.run([os.environ["QUALITY_BIN"], "scan", root],
                         capture_output=True, text=True, timeout=120)
    elapsed = perf_counter() - start
    if run.returncode != 3:
        raise RuntimeError(run.stderr)
    return elapsed, report(run.stderr, size)


def session_scan(process, size):
    start = perf_counter()
    print("scan", file=process.stdin, flush=True)
    for line in process.stdout:
        if line.strip() == "- Salida: 3":
            return perf_counter() - start, report(process.stderr.readline(), size)
        if line.startswith("- Salida:"):
            break
    raise RuntimeError("Unexpected session status")


def pair(process, root, size, rate, revision):
    if revision % 2:
        full, expected = complete(root, size)
    warm, actual = session_scan(process, size)
    if not revision % 2:
        full, expected = complete(root, size)
    if expected != actual:
        raise ValueError("Native parity failed")
    print(json.dumps({"files": size, "percent": rate, "revision": revision,
                      "full_ms": round(full * 1000, 2), "session_ms": round(warm * 1000, 2)}), flush=True)


def matrix(root, size):
    fixture.generate(root, size - 4)
    paths = sorted(root.glob("*/Item*.cs"), key=lambda path: int(path.stem[4:]))
    with subprocess.Popen([os.environ["QUALITY_BIN"], "session", root], text=True,
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE) as process:
        try:
            pair(process, root, size, 0, 0)
            snapshots = list(Path(os.environ["QUALITY_HOME"]).glob("session-*/incremental-v1/*/*/session.v1"))
            if len(snapshots) != 1 or not 0 < snapshots[0].stat().st_size <= 16 * 1024 * 1024:
                raise ValueError("Expected one bounded snapshot")
            for i, rate in enumerate(RATES * 3, 1):
                edit(paths, size * rate // 100, i)
                pair(process, root, size, rate, i)
            process.stdin.close()
            if process.wait(timeout=120) != 3:
                raise RuntimeError("Unexpected exit")
        finally:
            if process.poll() is None:
                process.kill()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as folder:
        home = Path(folder).resolve() / "private"
        pack = home / "packs/sonda-0.4.1-m3"
        pack.mkdir(parents=True)
        shutil.copy2(os.environ["SONDA_BIN"], pack / "sonda")
        os.environ["QUALITY_HOME"] = str(home)
        for total in SIZES:
            matrix(home.parent / str(total), total)
            if any(home.glob("session-*")):
                raise RuntimeError("Session cache survived EOF")
