"""Offline reference replacement check. Only compile inline synthetic classes."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile

from check_snapshot import scan


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def fixture(root, runtime):
    framework = Path(runtime["reference"]).resolve() / "System.Runtime.dll"
    compiler = Path(runtime["sdk"]) / "Roslyn/bincore/csc.dll"
    projects = []
    outputs = []
    sources = [
        "public class A { public static int Value() => 1; }",
        "public class B { public static int Get() => A.Value(); }",
        "public class C { public int Read() => B.Get(); }",
        "public class D { public int Read() => A.Value(); }",
        "public class Other {}",
    ]
    names = ["A", "B", "C", "D", "Other"]
    solution = root / "Example.slnx"
    solution.write_text("<Solution>" + "".join(
        f'<Project Path="{name}/{name}.csproj"/>' for name in names) + "</Solution>")
    for name, text, parent in zip(names, sources, [None, "A", "B", "A", None], strict=True):
        folder = root / name
        folder.mkdir()
        file = folder / (name + ".cs")
        file.write_text(text)
        item = "" if not parent else (
            f'<ItemGroup><ProjectReference Include="../{parent}/{parent}.csproj"/></ItemGroup>')
        (folder / (name + ".csproj")).write_text(
            '<Project Sdk="Microsoft.NET.Sdk"><PropertyGroup><TargetFramework>net8.0'
            '</TargetFramework></PropertyGroup>' + item + '</Project>')
        refs = [str(framework)]
        if parent:
            refs.append(str(root.parent / (parent + ".dll")))
        output = None
        if name in {"A", "B"}:
            output = str(root.parent / (name + ".dll"))
            subprocess.run([runtime["dotnet"], compiler, "-noconfig", "-nostdlib", "-nologo",
                            "-target:library", "-out:" + output,
                            *["-reference:" + ref for ref in refs], file], check=True)
        outputs.append(output)
        projects.append({"Name": name, "Folder": str(folder), "Language": "12", "Exe": False,
                         "Nullable": False, "Defines": [], "NoWarn": [], "References": refs,
                         "Sources": [str(file)]})
    files = [p for p in root.parent.rglob("*") if p.is_file()]
    files.append(framework)
    return {"root": str(root), "files": {str(p): digest(p) for p in files},
            "projects": projects, "outputs": outputs}


def check(root, expected, errors):
    result = scan(root, 3)
    info = json.loads((result / "result.json").read_bytes())["quality"]["snapshot"]
    assert not info["complete"]
    assert info["counts"]["rebuilt"] == expected
    assert info["counts"]["errors"] == errors
    return (result / info["diagnostics"]).read_bytes(), (result / info["graph"]).read_bytes()


def exercise(root):
    source = root / "A/A.cs"
    original = source.read_bytes()
    initial = check(root, list(range(5)), 0)
    source.write_text("public class A { public static int Value(int x = 1) => x; }")
    check(root, [0, 1, 2, 3], 0)
    consumer = root / "D/D.cs"
    consumer.write_text("public class D { public int Read() => A.Value(2); }")
    check(root, [3], 0)
    source.write_bytes(original)
    findings, _ = check(root, [3], 1)
    assert b"CS1501" in findings
    consumer.write_text("public class D { public int Read() => A.Value(); }")
    assert check(root, [], 0) == initial
    source.write_text("public class A { public static int Value() => ; }")
    scan(root, 2)
    source.write_bytes(original)
    assert check(root, [], 0) == initial


def verify():
    home = Path(os.environ["QUALITY_HOME"])
    runtime = json.loads((home / "roslyn/runtime.json").read_bytes())
    folder = home / "snapshots"
    folder.mkdir(exist_ok=True, mode=0o700)
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp).resolve() / "fixture"
        root.mkdir()
        data = fixture(root, runtime)
        path = folder / (hashlib.sha256(str(root).encode()).hexdigest() + ".json")
        with path.open("x") as handle:
            json.dump(data, handle)
        try:
            exercise(root)
        finally:
            path.unlink()


if __name__ == "__main__":
    verify()
