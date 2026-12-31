"""Offline lab only. Supply a trusted native tsc and a plain public source export."""
from collections import Counter
import json
from pathlib import Path
import re
import resource
import subprocess
import sys
import tempfile
import time


def invoke(executable, arguments, work):
    result = subprocess.run(
        [str(executable), *arguments], cwd=work, capture_output=True, text=True,
        timeout=60, check=False,
    )
    if result.returncode not in (0, 1, 2) or result.stderr:
        raise RuntimeError("Native compiler did not finish normally")
    return result.stdout


def sources(root, work):
    paths = []
    for item in sorted(root.rglob("*")):
        if item.is_symlink():
            raise ValueError("Only plain exports are accepted")
        if item.is_file() and item.suffix in (".ts", ".tsx"):
            target = work / "input" / item.relative_to(root)
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(item.read_bytes())
            paths.append(target.relative_to(work).as_posix())
    if not paths:
        raise ValueError("No TypeScript files")
    return paths


def validate(executable, root, mode, profile):
    if profile not in ("default", "single"):
        raise ValueError("Expected default or single")
    if mode not in ("strict", "loose") or not executable.is_absolute():
        raise ValueError("Supply an absolute trusted compiler path and strict or loose")
    if not root.is_dir() or root.is_symlink():
        raise ValueError("Expected plain source directory")
    if executable.resolve().is_relative_to(root.resolve()):
        raise ValueError("Compiler must be independent of the export")


def evaluate(executable, root, mode, profile="default"):
    validate(executable, root, mode, profile)
    with tempfile.TemporaryDirectory() as temp:
        work = Path(temp)
        if invoke(executable, ["--version"], work).strip() != "Version 7.0.2":
            raise ValueError("This lab expects native TypeScript 7.0.2")
        paths = sources(root, work)
        (work / "empty").mkdir()
        flags = ["--ignoreConfig", "--noEmit", "--noResolve", "--skipLibCheck",
                 "--pretty", "false", "--typeRoots", "./empty", "--jsx", "preserve",
                 "--strictNullChecks", str(mode == "strict").lower()]
        if profile == "single":
            flags.append("--singleThreaded")
        started = time.perf_counter()
        output = invoke(executable, flags + paths, work)
        elapsed = time.perf_counter() - started
        codes = Counter(re.findall(r"error (TS\d+):", output))
        if output and not codes:
            raise RuntimeError("Unexpected diagnostic format")
        peak = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
        return {"child_maxrss": peak, "profile": profile, "files": len(paths), "mode": mode, "ms": round(elapsed * 1000, 1),
                "errors": sum(codes.values()), "codes": dict(codes)}


if __name__ == "__main__":
    print(json.dumps(evaluate(Path(sys.argv[1]), Path(sys.argv[2]), *sys.argv[3:])))
