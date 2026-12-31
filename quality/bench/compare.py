"""Development only: compare local Sonda JSON with project-scoped Sonar issues."""
import argparse
import collections
import http.client
import json
import os
from pathlib import Path

PROJECT = "sonda-ai-cli"
RULES = json.loads(Path(__file__).with_name("rules.json").read_text())


def snapshot():
    token = Path(os.environ["SONAR_TOKEN_FILE"]).read_text().strip()
    client = http.client.HTTPConnection("127.0.0.1", 9000, timeout=30)
    rows = []
    total = None
    page = 1
    while total is None or len(rows) < total:
        query = f"componentKeys={PROJECT}&resolved=false&ps=500&p={page}"
        client.request("GET", "/api/issues/search?" + query,
                       headers={"Authorization": "Bearer " + token})
        response = client.getresponse()
        if response.status != 200:
            raise RuntimeError(f"Sonar HTTP {response.status}")
        data = json.load(response)
        count = data["paging"]["total"]
        if total not in (None, count) or (not data["issues"] and count):
            raise RuntimeError("Unstable result set")
        total = count
        for issue in data["issues"]:
            if issue["project"] != PROJECT:
                raise ValueError("Unexpected project")
            rows.append({"path": issue["component"].removeprefix(PROJECT + ":"),
                             "rule": issue["rule"], "line": issue.get("line")})
        page += 1
    client.close()
    return rows


def mapped(issue):
    rule = RULES.get(issue["rule"])
    if not rule:
        return "sonda:" + issue["rule"]
    ext = Path(issue["path"]).suffix
    lang = {".rs": "rust", ".ts": "typescript", ".tsx": "typescript",
            ".js": "javascript", ".jsx": "javascript"}.get(ext, "unknown")
    return f"{lang}:{rule}"


def compare(report, reference):
    def locations(issues, key):
        return collections.Counter((i["path"], i.get("line"), key(i)) for i in issues)
    local = locations(report["issues"], mapped)
    remote = locations(reference, lambda i: i["rule"])
    return local & remote, local - remote, remote - local


def summary(report, reference):
    groups = compare(report, reference)
    print("| Grupo | Total | Por regla |\n|---|---:|---|")
    for name, items in zip(("Coinciden", "Solo Sonda", "Solo SonarQube"), groups):
        counts = collections.Counter(k[2] for k in items.elements())
        detail = ", ".join(f"{k}: {v}" for k, v in counts.most_common())
        print(f"| {name} | {sum(items.values())} | {detail} |")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("report", type=Path)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--fetch", type=Path)
    source.add_argument("--reference", type=Path)
    args = parser.parse_args()
    if args.fetch:
        issues = snapshot()
        with args.fetch.open("x") as out:
            json.dump(issues, out)
    else:
        issues = json.loads(args.reference.read_text())
    summary(json.loads(args.report.read_text()), issues)
