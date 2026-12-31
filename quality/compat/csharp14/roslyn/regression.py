"""macOS developer check: alternate fresh M3d.7 and candidate standard scans."""
import ctypes as c
import json
import os
import shutil
import subprocess
import tempfile
import time
from pathlib import Path
from statistics import median

import fixture
from evaluate import REPORT_FIELDS

LIB = c.CDLL("/usr/lib/libproc.dylib")
FIELDS = (*REPORT_FIELDS, "confirmed_vulnerabilities")
GRAPH = "semantic-graph.json"
DIAGNOSTICS = "diagnostics.json"
SERVICE = "Application/PriceService.cs"
ORDER = """using Domain;
namespace Application.Orders;

public sealed class Quote{index}(IPriceCatalog catalog)
{{
    public decimal Calculate(int units, decimal rebate)
    {{
        if (units <= 0 || rebate < 0m || rebate > 1m)
            return 0m;
        decimal subtotal = catalog.GetPrice() * units;
        decimal delivery = units switch
        {{
            > 100 => 0m,
            > 20 => 2m,
            _ => {fee}m
        }};
        return subtotal * (1m - rebate) + delivery;
    }}
}}
"""


def rss(pid):
    """Sum resident bytes in the live process tree (Darwin PROC_PIDTASKINFO)."""
    children = (c.c_int * 128)()
    count = LIB.proc_listchildpids(pid, children, c.sizeof(children))
    if count >= len(children):
        raise RuntimeError("Process sample truncated")
    info = (c.c_uint64 * 64)()
    if LIB.proc_pidinfo(pid, 4, 0, info, c.sizeof(info)) <= 0:
        return 0
    return info[1] + sum(rss(child) for child in children[:max(0, count)] if child > 0)


def prepare(root, size, nested):
    fixture.generate(root)
    folder = root / "Application"
    paths = []
    for i in range(size):
        path = folder / (f"Orders/Region{i}/Quote.cs" if nested else f"Quote{i}.cs")
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(ORDER.format(index=i, fee=5), encoding="utf8")
        paths.append(path)
    return paths


def change(root, paths, step):
    if not step:
        return
    for i, path in enumerate(paths[:max(1, len(paths) // 20)]):
        path.write_text(ORDER.format(index=i, fee=5 + step), encoding="utf8")
    source = fixture.SOURCES[SERVICE]
    if step % 2:
        source = source.replace("GetPrice()", "GetCost()")
    (root / SERVICE).write_text(source, encoding="utf8")


def artifacts(directory):
    def read(name):
        return json.loads((directory / name).read_bytes())

    native = read("result.json")
    result = {key: native[key] for key in FIELDS}
    for name in (GRAPH, DIAGNOSTICS):
        data = read(name)
        if data.pop("run") != directory.name:
            raise RuntimeError("Mismatched scan identity")
        result[name] = data
    return result


def scan(binary, home, root):
    start = time.perf_counter()
    peak = 0
    with subprocess.Popen([binary, "scan", root], env=dict(os.environ, QUALITY_HOME=str(home)),
                          stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True) as process:
        while process.poll() is None:
            peak = max(peak, rss(process.pid))
            time.sleep(0.003)
        elapsed = (time.perf_counter() - start) * 1000
        message = process.stderr.read()
        if process.returncode != 3 or not peak:
            raise RuntimeError(f"Expected missing coverage, got {process.returncode}: {message}")
    directory = Path(message.split("Informe: ")[-1].strip()).parent
    return artifacts(directory), round(elapsed, 2), round(peak / 1048576, 2)


def provision(base, target):
    for name in ("packs", "roslyn"):
        shutil.copytree(Path(base) / name, target / name, symlinks=True)


def verify(rows, count, step):
    reference, current = (row[0] for row in rows)
    if reference != current:
        raise RuntimeError([k for k in reference if reference[k] != current[k]])
    if len(current["files"]) != count + 4 or len(current[GRAPH]["edges"]) < count:
        raise RuntimeError("Incomplete inventory or graph")
    errors = current[DIAGNOSTICS]
    if errors["compiler_count"] != step % 2 or ("CS1061" in json.dumps(errors)) != bool(step % 2):
        raise RuntimeError("Stale compiler evidence")


def trial(work, size, repeat, edits):
    root = work / "solution"
    paths = prepare(root, size, False)
    homes = [work / "before", work / "after"]
    binaries = [os.environ["REFERENCE_BIN"], os.environ["QUALITY_BIN"]]
    provision(os.environ["REFERENCE_HOME"], homes[0])
    provision(os.environ["CANDIDATE_HOME"], homes[1])
    for step in range(edits + 1):
        change(root, paths, step)
        rows = [None, None]
        first = (repeat + step) % 2
        for i in (first, 1 - first):
            rows[i] = scan(binaries[i], homes[i], root)
        verify(rows, size, step)
        yield [step, *rows[0][1:], *rows[1][1:]]


def benchmark(size, repeats=3, edits=2):
    measurements = []
    for repeat in range(repeats):
        with tempfile.TemporaryDirectory() as temp:
            for row in trial(Path(temp).resolve(), size, repeat, edits):
                print(size, repeat, row, flush=True)
                measurements.append(row)
    peak = max(row[4] for row in measurements)
    passed = peak < 256
    for cold in (True, False):
        group = [row for row in measurements if (row[0] == 0) == cold]
        before, after = (median(row[i] for row in group) for i in (1, 3))
        print("cold" if cold else "edits", size, before, after, peak, flush=True)
        passed &= after <= before
    return passed


if __name__ == "__main__" and not benchmark(int(os.environ.get("QUOTES", "256"))):
    raise SystemExit("Cold/edit median regression or RSS target missed")
