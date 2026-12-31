"""One-to-one reconciliation; never infer equivalence from message similarity."""
import json
from collections import defaultdict

OUTPUT = "diagnostics.json"
PAIRS = {
    "CS0219": "cs/unused-local-variable",
    "CS1717": "cs/self-assignment",
    "CS1718": "cs/identical-operands",
}


def distinct(rows):
    seen = set()
    for row in rows:
        identity = json.dumps(row, sort_keys=True)
        if identity not in seen:
            seen.add(identity)
            yield row


def groups(native, compiler):
    buckets = defaultdict(list)
    for issue in distinct(native):
        key = issue["path"], issue["line"], issue["column"], issue["rule"]
        buckets[key].append(("sonda", issue))
    for issue in distinct(compiler):
        path = f'{issue["Project"]}/{issue["File"]}'
        rule = PAIRS.get(issue["Id"]) if issue["Severity"] == "Warning" else None
        key = path, issue["Line"], issue["CharacterColumn"], rule or "roslyn:" + issue["Id"]
        buckets[key].append(("roslyn", issue))
    return buckets


def consolidate(native, compiler):
    findings = []
    for (path, line, column, rule), evidence in sorted(groups(native, compiler).items()):
        unique_pair = len(evidence) == 2 and len(dict(evidence)) == 2 and min(line, column) > 0
        batches = [evidence] if unique_pair else [[item] for item in evidence]
        for batch in batches:
            findings.append({"path": path, "line": line, "column": column,
                             "evidence": dict(batch), "matched_rule": rule if unique_pair else None})
    return findings


def inline(value):
    return "`" + " ".join(value.replace("`", "'").split()) + "`"


def render(item):
    evidence = item["evidence"]
    labels = []
    if "sonda" in evidence:
        native = evidence["sonda"]
        labels.append(f'Sonda {native["rule"]} ({native["severity"]})')
        message = native["message"]
    if "roslyn" in evidence:
        compiler = evidence["roslyn"]
        labels.append(f'Roslyn {compiler["Id"]} ({compiler["Severity"]})')
        message = compiler["Message"]
    location = item["path"]
    if item["line"]:
        location += f':{item["line"]}:{item["column"]}'
    return f"- {inline(location)} · {inline(' + '.join(labels))} · {inline(message)}"


def publish(directory, native, compiler):
    findings = consolidate(native, compiler)
    data = {"schema": 1, "run": directory.name, "column_unit": "unicode_scalar",
            "native_count": len(native), "compiler_count": len(compiler), "findings": findings}
    with (directory / OUTPUT).open("x", encoding="utf8") as output:
        json.dump(data, output, ensure_ascii=False)
    lines = [f"\n## Diagnósticos consolidados: {len(findings)}",
             f"\n[Evidencia por motor]({OUTPUT}) · columnas de caracteres desde 1.\n"]
    lines.extend(render(item) for item in findings)
    return "\n".join(lines) + "\n"
