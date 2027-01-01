"""Fail closed on local scanner benchmark evidence; never upload input reports."""
import json
import math
import sys
from pathlib import Path


def read(folder, name):
    return (folder / name).read_bytes()


def fresh_report(path):
    if path.parent.name != "reports" or not path.name.startswith("run-"):
        raise ValueError("Expected a private scan report")
    report = json.loads(read(path, "result.json"))
    counts = report["quality"]["snapshot"]["counts"]
    if counts["cached"] or not counts["trees"] or not counts["projects"]:
        raise ValueError("Missing fresh semantic analysis")
    if len(set(counts["rebuilt"])) != counts["projects"]:
        raise ValueError("Partial rebuild")
    return report


def cold_evidence(baseline, trials):
    reference = json.loads(read(baseline, "result.json"))
    fields = ("files", "gate", "issues", "measures", "confirmed_vulnerabilities", "hotspots")
    results = []
    for trial in trials:
        path = Path(trial["report"]).resolve(strict=True)
        report = fresh_report(path)
        row = {"home": str(path.parent.parent), "ms": trial["ms"], "peak_mib": trial["peak_mib"]}
        row["native"] = all(reference[key] == report[key] for key in fields)
        for kind in ("diagnostics", "graph"):
            name = f"snapshot-{kind}.ndjson"
            expected = read(baseline, name)
            row[kind] = bool(expected) and read(path, name) == expected
        results.append(row)
    return results


def positive(value):
    return not isinstance(value, bool) and isinstance(value, (int, float)) and math.isfinite(value) and value > 0


def cold_failures(cold):
    errors = []
    if len(cold) != 3 or len({row["home"] for row in cold}) != 3:
        errors.append("three independent cold homes required")
    for row in cold:
        errors.extend(trial_errors(row))
    return errors


def trial_errors(row):
    errors = []
    if not row["home"] or not positive(row["ms"]) or row["ms"] >= 35000:
        errors.append("cold latency")
    if not positive(row["peak_mib"]) or row["peak_mib"] > 256:
        errors.append("peak RSS")
    if not all(row[k] is True for k in ("native", "diagnostics", "graph")):
        errors.append("scan parity")
    return errors


def check(evidence):
    errors = cold_failures(evidence["cold"])
    if not all(evidence[key] is True for key in ("web_parity", "base_edges", "call_controls")):
        errors.append("web parity")
    contexts = evidence["contexts"]
    if set(contexts) != {"pinia", "zustand", "react", "vue"}:
        errors.append("missing context corpus")
    for row in contexts.values():
        if not all(positive(row[k]) for k in ("bytes", "tokens", "json_tokens")):
            errors.append("invalid context measurement")
        elif row["bytes"] > 4096 or row["tokens"] >= row["json_tokens"]:
            errors.append("context budget")
    return sorted(set(errors))


if __name__ == "__main__":
    manifest = json.loads(Path(sys.argv[1]).read_text(encoding="utf-8"))
    manifest["cold"] = cold_evidence(Path(manifest["baseline"]), manifest["trials"])
    failures = check(manifest)
    print(json.dumps({"passed": not failures, "failures": failures}))
    sys.exit(bool(failures))
