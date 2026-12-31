"""Compare an unmodified local web tree with its own warm and edited scans."""
from pathlib import Path
import os
import shutil
import sqlite3
import sys
import tempfile
import time

from check import scan


def run(root, label):
    started = time.perf_counter()
    folder, data = scan(root, "react", "vue", flags=("--graph",))
    ms = (time.perf_counter() - started) * 1000
    web = data["quality"]["web"]
    db = sqlite3.connect((folder / "graph.sqlite").as_uri() + "?mode=ro", uri=True)
    with db:
        edges = sorted(db.execute("SELECT * FROM edges").fetchall())
    db.close()
    print(label, round(ms, 1), "ms", len(data["files"]), "native files",
          len(data["issues"]), "issues", len(data["hotspots"]), "hotspots",
          len(web["files"]), "web files", len(web["findings"]), "observations",
          len(edges), "edges", web.get("reused"), "reused", flush=True)
    if label in ("cold", "full-edited"):
        assert web["reused"] == 0
    elif label == "warm":
        assert web["reused"] == len(web["files"])
    elif label == "edited":
        assert web["reused"] == len(web["files"]) - 1
    stable = {k: data[k] for k in ("files", "issues", "gate", "hotspots", "measures", "warnings",
                                     "duplications", "dependencies", "active_rules")}
    return stable, web["files"], web["findings"], web["skipped"], edges


def benchmark(source):
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp) / "app"
        if any(p.is_symlink() for p in source.rglob("*")):
            raise ValueError("Only plain exported source files are accepted")
        shutil.copytree(source, root)
        first = run(root, "cold")
        assert run(root, "warm") == first
        entry = root / ("main.tsx" if (root / "main.tsx").is_file() else "main.ts")
        original = entry.read_bytes()
        entry.write_bytes(original + b"\ndebugger;\n")
        changed = run(root, "edited")
        assert any(i["path"] == entry.name and i["rule"] == "js/no-debugger"
                   for i in changed[0]["issues"])
        # Use a separate empty cache with the same verified packs.
        old = os.environ["QUALITY_HOME"]
        home = root.parent / "fresh-home"
        shutil.copytree(Path(old) / "packs", home / "packs")
        os.environ["QUALITY_HOME"] = str(home)
        try:
            fresh = run(root, "full-edited")
            assert fresh == changed
        finally:
            os.environ["QUALITY_HOME"] = old
        entry.write_bytes(original)
        assert run(root, "restored") == first


if __name__ == "__main__":
    benchmark(Path(sys.argv[1]).resolve())
