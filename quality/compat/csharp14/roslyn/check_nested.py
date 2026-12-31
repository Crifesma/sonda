"""Exercise duplicate filenames and exact diagnostics through the normal CLI."""
import os
import tempfile
import shutil
from pathlib import Path

from fixture import build
from regression import DIAGNOSTICS, GRAPH, ORDER, prepare, provision, scan

HANDLER = """using System.Threading;
using System.Threading.Tasks;
using Application.Orders;
namespace Application.Checkout;

public sealed record Order(int Units, decimal Discount);
public sealed class Handler(Quote0 quote)
{
    public async Task<decimal> ExecuteAsync(Order order, CancellationToken token)
    {
        token.ThrowIfCancellationRequested();
        await Task.Yield();
        return quote.Calculate(order.Units, order.Discount);
    }
}
"""


def check_snapshot(data, expected, broken):
    graph = data[GRAPH]
    paths = {edge["file"] for edge in graph["edges"] if edge["kind"] == "calls"}
    if paths.intersection(expected) != expected - broken:
        raise RuntimeError("Lost or stale call edges")
    findings = data[DIAGNOSTICS]["findings"]
    errors = {item["path"] for item in findings
              if item["evidence"].get("roslyn", {}).get("Id") == "CS1061"}
    if errors != broken or data[DIAGNOSTICS]["compiler_count"] != len(broken):
        raise RuntimeError(f"Unexpected compiler diagnostics: {errors}")
    if graph["partial"] != bool(broken):
        raise RuntimeError("Unexpected graph completeness")


def edit(hot, state, size, i):
    if state == "delete":
        hot.unlink()
    else:
        source = ORDER.format(index=size - 1, fee=5 + i)
        if state == "broken":
            source = source.replace("GetPrice()", "GetCost()")
        hot.write_text(source, encoding="utf8")


def oracle(work, root, size):
    # Only build copies of this generator's own synthetic solution.
    config = work / "NuGet.Config"
    config.write_text("<configuration><packageSources><clear/></packageSources></configuration>",
                      encoding="utf8")
    for state, expected in (("clean", []), ("broken", ["CS1061"])):
        copy = work / state
        shutil.copytree(root, copy)
        edit(copy / f"Application/Orders/Region{size - 1}/Quote.cs", state, size, 0)
        print("SDK", state, build(copy, config, expected), flush=True)


def exercise(work, size):
    root = work / "shop"
    quotes = prepare(root, size, True)
    handler = root / "Application/Checkout/Handler.cs"
    handler.parent.mkdir()
    handler.write_text(HANDLER, encoding="utf8")
    home = work / "warm"
    template = os.environ["CANDIDATE_HOME"]
    binary = os.environ["QUALITY_BIN"]
    provision(template, home)
    hot = quotes[-1]
    key = hot.relative_to(root).as_posix()
    expected = {p.relative_to(root).as_posix() for p in quotes}
    for i, state in enumerate(("clean", "broken", "delete", "restore", "broken", "repair")):
        edit(hot, state, size, i)
        fresh = work / f"cold{i}"
        provision(template, fresh)
        cached, elapsed, peak = scan(binary, home, root)
        control, _, cold_peak = scan(binary, fresh, root)
        if cached != control or max(peak, cold_peak) >= 256:
            raise RuntimeError("Cold parity or memory guard failed")
        present = state != "delete"
        if (key in cached[GRAPH]["inputs"]) != present:
            raise RuntimeError("Stale graph inventory")
        check_snapshot(cached, expected if present else expected - {key},
                       {key} if state == "broken" else set())
        print(state, elapsed, peak, cold_peak, flush=True)
    oracle(work, root, size)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as temp:
        exercise(Path(temp).resolve(), 64)
