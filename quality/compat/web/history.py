"""Replay local, archived Sonar coordinates against an exact web/src export."""
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import sys

from check import scan


def inventory(root):
    return {item.relative_to(root).as_posix(): sha256(item.read_bytes()).hexdigest()
            for item in root.rglob("*") if item.is_file()}


def compare(root, reference):
    if inventory(root) != reference["files"]:
        raise ValueError("Web export differs from labeled revision")
    labels = reference["labels"]
    expected = {(path, line) for path, line, _ in labels}
    print(reference["revision"], "Sonar", len(labels), "locations", len(expected),
          Counter(rule for _, _, rule in labels))
    for packs in ((), ("react",)):
        _, report = scan(root, *packs)
        supplemental = report["quality"].get("web", {}).get("findings", [])
        observed = report["issues"] + supplemental
        matched = expected & {(item["path"], item["line"]) for item in observed}
        print(packs, "native", len(report["issues"]), "supplemental", len(supplemental),
              "same line (not equivalence)", len(matched), Counter(item["rule"] for item in observed))


if __name__ == "__main__":
    compare(Path(sys.argv[1]).resolve(), json.loads(Path(sys.argv[2]).read_text()))
