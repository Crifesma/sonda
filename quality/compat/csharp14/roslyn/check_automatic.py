"""Check offline profile selection, branch drift and an SDK-only library."""
import json
import os
from pathlib import Path
import shutil
import tempfile

from check_dependencies import fixture
from check_discovery import catalog_path, install
from check_snapshot import scan

SNAPSHOT = "snapshot"
COUNTS = "counts"
RESULT = "result.json"
LOCAL = "local-profile"


def read(root):
    report = scan(root, 3)
    return json.loads((report / RESULT).read_bytes())["quality"]


def profile(folder, home):
    source = folder / "source"
    source.mkdir()
    runtime = json.loads((home / "roslyn/runtime.json").read_bytes())
    manifest = fixture(source, runtime)
    replica = folder / "replica"
    shutil.copytree(source, replica)
    install(source, home, manifest)
    try:
        alternate = folder / "alternate"
        second = json.loads(json.dumps(manifest).replace(str(source), str(alternate)))
        install(alternate, home, second)
        try:
            scan(replica, 2)
        finally:
            catalog_path(alternate, home).unlink()
        report = read(replica)[SNAPSHOT][COUNTS]
        assert report["origin"] == LOCAL and report["errors"] == 0
        assert not catalog_path(replica, home).exists()
        assert read(replica)[SNAPSHOT][COUNTS]["cached"]
        other = replica / "Other/Other.cs"
        other.write_text("class Test { int Read()=>Missing(); }")
        counts = read(replica)[SNAPSHOT][COUNTS]
        assert counts["rebuilt"] == [4] and counts["errors"] == 1
        mismatch = folder / "mismatch"
        shutil.copytree(replica, mismatch)
        assert read(mismatch).get(SNAPSHOT, {}).get(COUNTS, {}).get("origin") != LOCAL
        (replica / "Other/Other.csproj").write_text("<Project/>")
        assert SNAPSHOT not in read(replica)
    finally:
        catalog_path(source, home).unlink()
    scan(replica, 2)


def standalone(folder):
    root = folder / "independent"
    lib = root / "Library"
    lib.mkdir(parents=True)
    (root / "Demo.slnx").write_text('<Solution><Project Path="Library/Library.csproj"/></Solution>')
    (lib / "Library.csproj").write_text(
        '<Project Sdk="Microsoft.NET.Sdk"><PropertyGroup><TargetFramework>net10.0</TargetFramework>'
        '<ImplicitUsings>enable</ImplicitUsings></PropertyGroup></Project>')
    (lib / "Code.cs").write_text("public class Sample { public List<int> Data => new(); }")
    counts = read(root)[SNAPSHOT][COUNTS]
    assert counts["origin"] == "installed-sdk" and counts["errors"] == 0
    assert read(root)[SNAPSHOT][COUNTS]["cached"]


if __name__ == "__main__":
    scanner_home = Path(os.environ["QUALITY_HOME"])
    (scanner_home / "snapshots").mkdir(exist_ok=True, mode=0o700)
    with tempfile.TemporaryDirectory() as temp:
        workspace = Path(temp).resolve()
        profile(workspace, scanner_home)
        standalone(workspace)
