"""Measure real edits with a single isolated worker at a time (macOS RSS)."""
import json
import resource
import sys
import tempfile
from contextlib import closing
from pathlib import Path
from statistics import median
from time import perf_counter

from fixture import generate
from relations import inventory
from semantic import GraphSession

FANOUT = {"Composition": 1, "Infrastructure": 2, "Domain": 4}


def measure(session, root, mode, fanout):
    start = perf_counter()
    inputs = inventory(root)
    reply = (session.inspect(root, inputs) if mode == "incremental"
             else session.analyze(root, []))
    if inventory(root) != inputs or reply["errors"]:
        raise ValueError("Unexpected input change or compiler error")
    duration = (perf_counter() - start) * 1000
    full = mode == "full" or reply["first"]
    if len(reply["rebuilt"]) != (4 if full else fanout) or reply["parsed"] != (200 if full else 1):
        raise ValueError("Unexpected invalidation")
    return duration


def benchmark(command, root, mode):
    generate(root, 196)
    paths = {name: next((root / name).glob("*.cs")) for name in FANOUT}
    samples = {name: [] for name in FANOUT}
    with closing(GraphSession(command)) as session:
        for index in range(513):
            for name, count in FANOUT.items():
                with paths[name].open("a", encoding="utf8") as stream:
                    stream.write(f"\n// edit {index}")
                samples[name].append(measure(session, root, mode, count))
    peak = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss / 1048576
    print(json.dumps({"peak_mib": peak, "workers": session.generation,
                      "median_p95_ms": {k: [median(v), sorted(v)[487]] for k, v in samples.items()}}))
    if peak > 256:
        raise MemoryError("Worker exceeded 256 MiB")


if __name__ == "__main__":
    if sys.platform != "darwin" or sys.argv[1] not in ("full", "incremental"):
        raise SystemExit("Expected macOS and full|incremental followed by graph worker command")
    with tempfile.TemporaryDirectory() as directory:
        benchmark(sys.argv[2:], Path(directory) / "Solution", sys.argv[1])
