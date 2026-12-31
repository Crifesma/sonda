"""Opt-in local experiment: overlap the unmodified CLI and a Roslyn sidecar."""
import json
import os
import select
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
from pathlib import Path
from statistics import median
from time import perf_counter

from projects import has_solution, solution, sources

MODES = ("native", "fresh", "resident")
REPORT_FIELDS = ("files", "issues", "warnings", "gate", "hotspots")


def elapsed(start):
    return round((perf_counter() - start) * 1000, 3)


def receive(process):
    if not select.select([process.stdout], [], [], 30)[0]:
        raise TimeoutError("Roslyn response timeout")
    line = process.stdout.readline()
    if not line:
        raise RuntimeError("Roslyn exited without a response")
    return line.strip()


@contextmanager
def worker(command, *, env=None):
    start = perf_counter()
    with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          text=True, encoding="utf8", env=env) as process:
        try:
            if receive(process) != "READY":
                raise RuntimeError("Invalid worker greeting")
            yield process, elapsed(start)
            process.stdin.close()
            if process.wait(timeout=5):
                raise RuntimeError("Worker failed on shutdown")
        finally:
            if process.poll() is None:
                process.kill()


def request(process, folder, expected, hashes=None):
    start = perf_counter()
    projects = solution(folder) if has_solution(folder) else None
    if not projects and not list(folder.glob("*.cs")):
        raise ValueError("Missing solution or source files")
    if projects and hashes is not None:
        for project in projects:
            project["Hashes"] = [hashes[Path(f).relative_to(folder).as_posix()] for f in project["Files"]]
    print(json.dumps(projects) if projects else folder, file=process.stdin, flush=True)
    result = json.loads(receive(process))
    result["request_ms"] = elapsed(start)
    validate_reply(projects, result, folder, expected)
    return result


def validate_reply(projects, result, folder, expected):
    if projects and result["projects"] != [p["Name"] for p in projects]:
        raise ValueError("Unexpected project order")
    if result["files"] != len(sources(folder)) or (expected is not None and result["errors"] != expected):
        raise ValueError(f"Unexpected diagnostics: {result}")


def controls(process):
    with tempfile.TemporaryDirectory() as temp:
        folder = Path(temp)
        source = folder / "Control.cs"
        for value, errors in [('"bad"', ["CS0029"]), ("1", []), ("missing", ["CS0103"])]:
            source.write_text(f"public class C {{ public int Value => {value}; }}\n")
            request(process, folder, errors)


def native_scan(folder, incremental=False, *, bounded=False):
    command = [os.environ["QUALITY_BIN"], "scan", folder]
    if incremental:
        command.append("--incremental")
    if bounded:
        command.append("--bounded")
    result = subprocess.run(command,
                            capture_output=True, text=True, timeout=120, check=False)
    return read_report(folder, result.returncode, result.stderr)


def read_report(folder, code, stderr):
    if code not in (0, 1, 3):
        raise RuntimeError(f"CLI failed: {code}")
    summary = next(line.removeprefix("Informe: ") for line in stderr.splitlines()
                   if line.startswith("Informe: "))
    report = json.loads(Path(summary).with_name("result.json").read_bytes())
    if len(report["files"]) != len(sources(folder)):
        raise ValueError("Incomplete native inventory")
    return code, report, Path(summary).parent


def fields(report):
    return {key: report[key] for key in REPORT_FIELDS}


def scan(folder):
    code, report, _ = native_scan(folder)
    return code, fields(report)


def trial(pool, folder, mode, command, resident):
    start = perf_counter()
    native = pool.submit(scan, folder)
    metrics = {}
    if mode == "fresh":
        with worker(command) as (process, startup):
            metrics = request(process, folder, [])
            metrics["startup_ms"] = startup
    elif mode == "resident":
        metrics = request(resident, folder, [])
    report = native.result()
    return report, dict(metrics, total_ms=elapsed(start), exit_code=report[0])


def evaluate(folder, command):
    reference = scan(folder)
    samples = {mode: [] for mode in MODES}
    with worker(command) as (resident, startup), ThreadPoolExecutor(max_workers=1) as pool:
        first = request(resident, folder, [])
        for i in range(12):
            for mode in MODES[i % 3:] + MODES[:i % 3]:
                report, metrics = trial(pool, folder, mode, command, resident)
                if report != reference:
                    raise ValueError(f"Native report changed in {mode}")
                samples[mode].append(metrics)
        controls(resident)
    medians = {mode: {key: median(row[key] for row in rows)
                      for key in rows[0] if key != "errors"} for mode, rows in samples.items()}
    return {"startup_ms": startup, "first": first, "medians": medians, "samples": samples}


if __name__ == "__main__":
    corpus = Path(sys.argv[1]).resolve(strict=True)
    args = sys.argv[2:]
    if not args or not Path(args[0]).is_absolute() or not list(corpus.glob("*.cs")):
        raise ValueError("Supply a nonempty fixture directory and absolute worker command")
    print(json.dumps(evaluate(corpus, args)))
