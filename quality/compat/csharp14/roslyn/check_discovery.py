"""Verify source and project discovery invalidates only trusted semantics."""
import hashlib
import json
import os
import shutil
import tempfile
from pathlib import Path

from check_dependencies import fixture
from check_snapshot import scan

RESULT_FILE = "result.json"
PROJECT_START = '<Project Sdk="Microsoft.NET.Sdk"><PropertyGroup>'
REFRESH = "refresh_required"


def catalog_path(root, home):
    key = hashlib.sha256(str(root).encode()).hexdigest()
    return home / "snapshots" / f"{key}.json"


def install(root, home, manifest):
    catalog_path(root, home).write_text(json.dumps(manifest), encoding="utf8")


def analyze(root, expected_rebuilt):
    report = scan(root, 3)
    result = json.loads((report / RESULT_FILE).read_bytes())
    info = result["quality"]["snapshot"]
    assert not info["complete"]
    assert info["counts"]["rebuilt"] == expected_rebuilt
    diagnostics = (report / info["diagnostics"]).read_bytes()
    graph = (report / info["graph"]).read_bytes()
    return report, diagnostics, graph


def changes(report):
    return json.loads((report / "changes.json").read_bytes())


def source_edits(root, other):
    added = other / "New.cs"
    renamed = other / "Renamed.cs"
    added.write_text("public class New { public int Read() => MissingName(); }", encoding="utf8")
    report, diagnostics, _ = analyze(root, [4])
    assert changes(report)["added"] == ["Other/New.cs"]
    assert b"CS0103" in diagnostics and b"Other/New.cs" in diagnostics
    added.rename(renamed)
    report, diagnostics, _ = analyze(root, [4])
    assert changes(report)["renamed"] == {"Other/New.cs": "Other/Renamed.cs"}
    assert b"Other/New.cs" not in diagnostics
    assert b"CS0103" in diagnostics and b"Other/Renamed.cs" in diagnostics
    renamed.unlink()
    report, diagnostics, graph = analyze(root, [])
    assert changes(report)["removed"] == ["Other/Renamed.cs"]
    return diagnostics, graph


def independent_library(root):
    folder = root / "Library"
    folder.mkdir()
    project = folder / "Library.csproj"
    source = folder / "Call.cs"
    xml = (PROJECT_START +
           '<TargetFramework>net10.0</TargetFramework><Nullable>enable</Nullable>'
           '</PropertyGroup></Project>')
    project.write_text(xml, encoding="utf8")
    source.write_text("class Probe { int Read() => Missing(); }", encoding="utf8")
    report, diagnostics, graph = analyze(root, [5])
    assert not changes(report)[REFRESH] and b"CS0103" in diagnostics
    assert analyze(root, [])[1:] == (diagnostics, graph)
    project.write_text(xml.replace("enable", "disable"), encoding="utf8")
    analyze(root, [5])
    project.write_text(xml.replace("</Project>", "<Import Project='x'/></Project>"), encoding="utf8")
    assert changes(scan(root, 3))[REFRESH]
    shutil.rmtree(folder)


def library(root, name, source, reference=None):
    folder = root / name
    folder.mkdir()
    item = (f'<ItemGroup><ProjectReference Include="../{reference}/{reference}.csproj" />'
            '</ItemGroup>') if reference else ""
    project = (PROJECT_START +
               '<TargetFramework>net10.0</TargetFramework></PropertyGroup>'
               f'{item}</Project>')
    (folder / f"{name}.csproj").write_text(project, encoding="utf8")
    (folder / f"{name}.cs").write_text(source, encoding="utf8")
    return folder


def referenced_libraries(root):
    producer = consumer = duplicate = None
    try:
        producer = library(root, "Producer", "public class Producer { public static int Get() => 1; }")
        consumer = library(root, "Consumer", "public class Consumer { public int Read() => Producer.Get(); }",
                           "Producer")
        report, diagnostics, _ = analyze(root, [5, 6])
        counts = json.loads((report / RESULT_FILE).read_bytes())["quality"]["snapshot"]["counts"]
        assert counts["errors"] == 0 and not diagnostics

        (producer / "Producer.cs").write_text(
            "public class Producer { public static int GetValue() => 1; }", encoding="utf8")
        report, diagnostics, _ = analyze(root, [5, 6])
        counts = json.loads((report / RESULT_FILE).read_bytes())["quality"]["snapshot"]["counts"]
        assert counts["errors"] == 1 and b"CS0117" in diagnostics and b"Consumer/Consumer.cs" in diagnostics

        project = producer / "Producer.csproj"
        original = project.read_text(encoding="utf8")
        cycle = ('<ItemGroup><ProjectReference Include="../Consumer/Consumer.csproj" />'
                 '</ItemGroup>')
        project.write_text(original.replace("</Project>", f"{cycle}</Project>"), encoding="utf8")
        assert changes(scan(root, 3))[REFRESH]
        project.write_text(original, encoding="utf8")

        duplicate = root / "Twin"
        duplicate.mkdir()
        (duplicate / "Producer.csproj").write_text(original, encoding="utf8")
        assert changes(scan(root, 3))[REFRESH]
    finally:
        for folder in (producer, consumer, duplicate):
            if folder is not None:
                shutil.rmtree(folder, ignore_errors=True)


def verify():
    home = Path(os.environ["QUALITY_HOME"])
    runtime = json.loads((home / "roslyn/runtime.json").read_bytes())
    (home / "snapshots").mkdir(exist_ok=True, mode=0o700)
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp).resolve() / "fixture"
        root.mkdir()
        manifest = fixture(root, runtime)
        for library in Path(runtime["reference"]).resolve().glob("*.dll"):
            manifest["files"][str(library)] = hashlib.sha256(library.read_bytes()).hexdigest()
        path = catalog_path(root, home)
        other = root / "Other"
        new_project = root / "NewProject"
        scratch = [other / "bin/Generated.cs", other / "obj/Generated.cs"]
        install(root, home, manifest)
        try:
            base_report, base_diagnostics, base_graph = analyze(root, [0, 1, 2, 3, 4])
            base_counts = json.loads((base_report / RESULT_FILE).read_bytes())["quality"]["snapshot"]["counts"]
            assert source_edits(root, other) == (base_diagnostics, base_graph)
            independent_library(root)
            referenced_libraries(root)
            new_project.mkdir()
            (new_project / "NewProject.csproj").write_text(
                PROJECT_START +
                '<TargetFramework>net8.0</TargetFramework></PropertyGroup></Project>',
                encoding="utf8",
            )
            (new_project / "NewProject.cs").write_text("public class NewProject {}", encoding="utf8")
            report = scan(root, 3)
            result = json.loads((report / RESULT_FILE).read_bytes())
            assert "snapshot" not in result["quality"]
            assert (report / "changes.json").is_file()
            shutil.rmtree(new_project)
            _, diagnostics, graph = analyze(root, [])
            assert (diagnostics, graph) == (base_diagnostics, base_graph)

            for scratch_file in scratch:
                scratch_file.parent.mkdir(parents=True, exist_ok=True)
                scratch_file.write_text("public class Generated {}", encoding="utf8")
            report, diagnostics, graph = analyze(root, [])
            counts = json.loads((report / RESULT_FILE).read_bytes())["quality"]["snapshot"]["counts"]
            assert counts["trees"] == base_counts["trees"]
            assert all(str(path.relative_to(root)).encode() not in diagnostics + graph for path in scratch)
        finally:
            path.unlink(missing_ok=True)


if __name__ == "__main__":
    verify()
