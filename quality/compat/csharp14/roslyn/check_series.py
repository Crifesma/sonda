"""Compare independent snapshots across the small-project recycle boundary."""
import json
import os
from pathlib import Path
import shutil
import tempfile
from unittest.mock import patch

from check_snapshot import scan


def fixture(root):
    paths = []
    for index in range(18):
        name = f"Library{index:02}"
        folder = root / name
        folder.mkdir(parents=True)
        project = folder / f"{name}.csproj"
        project.write_text('<Project Sdk="Microsoft.NET.Sdk"><PropertyGroup>'
                           '<TargetFramework>net10.0</TargetFramework><ImplicitUsings>enable</ImplicitUsings></PropertyGroup></Project>')
        method = "Missing()" if index == 1 else "Get()"
        (folder / "Code.cs").write_text(
            f"public class Sample {{ int Get()=>{index}; int Read()=>{method}; }}")
        paths.append(f'<Project Path="{project.relative_to(root).as_posix()}"/>')
    # Reverse dependency order visits this odd-sized project last, after recycling.
    for index in range(63):
        method = "Missing()" if index == 62 else str(index)
        (root / "Library00" / f"Extra{index:02}.cs").write_text(
            f"public class Extra{index} {{ int Read()=>{method}; }}")
    (root / "Demo.slnx").write_text("<Solution>" + "".join(paths) + "</Solution>")


def capture(root, home, series):
    original = Path(os.environ["QUALITY_HOME"])
    home.mkdir(mode=0o700)
    for pack in ("packs", "roslyn"):
        shutil.copytree(original / pack, home / pack, symlinks=True)
    receipt = home / "roslyn/runtime.json"
    runtime = json.loads(receipt.read_bytes())
    if not series:
        runtime.pop("series", None)
        receipt.write_text(json.dumps(runtime))
    else:
        assert runtime["series"]
    with patch.dict(os.environ, {"QUALITY_HOME": str(home)}):
        report = scan(root, 3)
        info = json.loads((report / "result.json").read_bytes())["quality"]["snapshot"]
        counts = info["counts"]
        assert counts["errors"] == 2 and counts["projects"] == 18 and not counts["cached"]
        assert not list(home.glob(".tmp*"))
        return tuple((report / info[key]).read_bytes() for key in ("diagnostics", "graph"))


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as temp:
        base = Path(temp).resolve()
        source = base / "source"
        fixture(source)
        assert capture(source, base / "series", True) == capture(source, base / "legacy", False)
