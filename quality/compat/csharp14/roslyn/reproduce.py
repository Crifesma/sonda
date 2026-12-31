"""Run stress or paired wall-time checks on the immutable M3c fixtures."""
import hashlib
import json
import resource
import sys
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
from pathlib import Path
from time import perf_counter

from bounded import MAX_REQUESTS, RSS_TARGET, Session
from evaluate import elapsed, scan
from projects import sources
from semantic import GraphSession, parallel


def stress(folder, command, count=500):
    if sys.platform != "darwin":
        raise RuntimeError("Peak RSS accounting below expects macOS bytes")
    start = perf_counter()
    with closing(Session(command)) as session:
        rows = [session.analyze(folder, []) for _ in range(count)]
    peak = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
    if not max(row["rss_bytes"] for row in rows) <= peak <= RSS_TARGET:
        raise MemoryError(f"Invalid peak or budget exceeded: {peak}")
    return {"peak_bytes": peak, "wall_ms": elapsed(start), "rows": rows}


def endurance(folder, command):
    return stress(folder, command, 3 * MAX_REQUESTS + 1)


def reference_scan(folder):
    reference = scan(folder)
    status, report = reference
    hashes = {path.relative_to(folder).as_posix(): hashlib.sha256(path.read_bytes()).hexdigest()
              for path in sources(folder)}
    if hashes != {item["path"]: item["sha256"] for item in report["files"]}:
        raise ValueError("Unexpected native inventory")
    if status != 3 or report["warnings"] or report["issues"] or not report["gate"]["passed"]:
        raise ValueError("Expected clean M3c fixture with missing coverage")
    return reference


def block(pool, folder, reference, session):
    rows = []
    for _ in range(12):
        start = perf_counter()
        if session and "--graph" in session.command:
            result, metrics, _, _ = parallel(pool, session, folder)
            if metrics["errors"] or not metrics["edges"]:
                raise ValueError("Unexpected graph fixture result")
        else:
            native = pool.submit(scan, folder)
            metrics = session.analyze(folder, []) if session else {}
            result = native.result()
        if result != reference:
            raise ValueError("Unexpected native report change")
        metrics["total_ms"] = elapsed(start)
        rows.append(metrics)
    return rows


def paired(folder, command):
    reference = reference_scan(folder)
    rows = {"native": [], "bounded": []}
    with ThreadPoolExecutor(max_workers=1) as pool:
        for mode in ("native", "bounded", "bounded", "native"):
            with closing(GraphSession(command, lifetime=6)) as session:
                active = session if mode == "bounded" else None
                rows[mode].extend(block(pool, folder, reference, active))
    return rows


if __name__ == "__main__":
    run = {"stress": stress, "endurance": endurance, "paired": paired}[sys.argv[1]]
    corpus = Path(sys.argv[2]).resolve(strict=True)
    if not Path(sys.argv[3]).is_absolute() or not sources(corpus):
        raise ValueError("Supply a nonempty fixture and absolute worker command")
    print(json.dumps(run(corpus, sys.argv[3:])))
