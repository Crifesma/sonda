"""Exercise the default scan on a trusted synthetic, reconstructed solution."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile


def scan(root, expected):
    proc = subprocess.run([os.environ["QUALITY_BIN"], "scan", root],
                          capture_output=True, text=True, check=False)
    if proc.returncode != expected:
        raise AssertionError((proc.returncode, proc.stderr[:200]))
    if expected == 3:
        return Path(proc.stderr.split("Informe: ")[-1].strip()).parent
    return None


def manifest(root, reference):
    project = root / "Sample.csproj"
    project.write_text('<Project Sdk="Microsoft.NET.Sdk"><PropertyGroup>'
                       '<TargetFramework>net8.0</TargetFramework></PropertyGroup></Project>')
    (root / "Sample.slnx").write_text('<Solution><Project Path="Sample.csproj"/></Solution>')
    source = root / "Example.cs"
    source.write_text("class Example { int F() => Missing(); }")
    inputs = [*root.iterdir(), reference]
    project_data = {
        "Name": "Sample", "Folder": str(root), "Language": "12", "Exe": False,
        "Nullable": False, "Defines": [], "NoWarn": [],
        "References": [str(reference)], "Sources": [str(source)],
    }
    return {
        "root": str(root), "projects": [project_data],
        "files": {str(p): hashlib.sha256(p.read_bytes()).hexdigest() for p in inputs},
    }


def verify():
    home = Path(os.environ["QUALITY_HOME"])
    folder = home / "snapshots"
    folder.mkdir(exist_ok=True, mode=0o700)
    with tempfile.TemporaryDirectory() as temp:
        scratch = Path(temp).resolve()
        root = scratch / "project"
        root.mkdir()
        runtime = json.loads((home / "roslyn/runtime.json").read_bytes())
        reference = scratch / "System.Runtime.dll"
        original = (Path(runtime["reference"]) / reference.name).read_bytes()
        reference.write_bytes(original)
        data = manifest(root, reference)
        path = folder / (hashlib.sha256(str(root).encode()).hexdigest() + ".json")
        with path.open("x") as handle:
            json.dump(data, handle)
        try:
            for reuse in (False, True):
                result = scan(root, 3)
                info = json.loads((result / "result.json").read_bytes())["quality"]["snapshot"]
                assert not info["complete"] and info["counts"]["cached"] == reuse
                assert info["counts"]["errors"] == 1
                assert "CS0103" in (result / info["diagnostics"]).read_text()
                assert (result / info["graph"]).is_file()
            # A warm cache must not hide a changed assembly. Touch only our copy.
            reference.write_bytes(original[:-1])
            scan(root, 2)
            reference.write_bytes(original)
            restored = scan(root, 3)
            for stream in ("diagnostics", "graph"):
                name = info[stream]
                assert (restored / name).read_bytes() == (result / name).read_bytes()
            (root / "Example.cs").write_text("class Example {}")
            scan(root, 2)
        finally:
            path.unlink()
        assert "snapshot" not in json.loads((scan(root, 3) / "result.json").read_bytes())["quality"]


if __name__ == "__main__":
    verify()
