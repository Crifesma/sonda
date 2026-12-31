"""Exercise profile-free SDK restore against a synthetic local cache only."""
import os
from pathlib import Path
import tempfile
from unittest.mock import patch

from check_automatic import read, SNAPSHOT, COUNTS
from check_snapshot import scan


def solution(root):
    projects = ("Library", "Consumer")
    for name in projects:
        folder = root / name
        folder.mkdir(parents=True)
        item = ('<ProjectReference Include="../Library/Library.csproj"/>' if name == "Consumer"
                else '<PackageReference Include="Demo.Local" Version="1.0.0"/>')
        (folder / f"{name}.csproj").write_text(
            '<Project Sdk="Microsoft.NET.Sdk"><PropertyGroup><TargetFramework>net10.0'
            f'</TargetFramework></PropertyGroup><ItemGroup>{item}</ItemGroup></Project>')
    (root / "Demo.slnx").write_text('<Solution>' + ''.join(
        f'<Project Path="{p}/{p}.csproj"/>' for p in projects) + '</Solution>')
    (root / "Library/Code.cs").write_text("public class Sample {}")
    (root / "Consumer/Code.cs").write_text("public class Child : Sample {}")


def exercise(folder):
    root = folder / "source"
    solution(root)
    cache = folder / "packages"
    cache.mkdir()
    with patch.dict(os.environ, {"NUGET_PACKAGES": str(cache)}):
        scan(root, 2)
        package = cache / "demo.local/1.0.0"
        package.mkdir(parents=True)
        (package / ".nupkg.metadata").write_text('{"version":2,"contentHash":"AAAA"}')
        (package / "demo.local.nuspec").write_text(
            '<package><metadata><id>Demo.Local</id><version>1.0.0</version>'
            '<authors>Example</authors><description>Fixture</description></metadata></package>')
        counts = read(root)[SNAPSHOT][COUNTS]
        assert counts["origin"] == "offline-restore" and counts["errors"] == 0
        assert read(root)[SNAPSHOT][COUNTS]["cached"]
        (root / "Consumer/Code.cs").write_text("public class Child : Undefined {}")
        counts = read(root)[SNAPSHOT][COUNTS]
        assert counts["errors"] == 1 and counts["rebuilt"] == [0]
        assert not list(root.rglob("obj"))


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as temp:
        exercise(Path(temp).resolve())
