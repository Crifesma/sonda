"""Offline cross-assembly controls for the synthetic solution worker."""
import json
import sys
import tempfile
from contextlib import closing
from pathlib import Path

import fixture
from bounded import Session
from projects import solution


def diagnostics(root, session):
    fixture.generate(root)
    results = {}
    session.analyze(root, [])
    for case, expected in fixture.MUTATIONS.items():
        relative = fixture.EDITS[case][0]
        fixture.mutate(root, case)
        result = session.analyze(root, [expected])
        issue, = result["diagnostics"]
        location = f'{issue["Project"]}/{issue["File"]}'
        consumer = "Composition/Registration.cs" if case == "internal" else relative
        if location != consumer or issue["Id"] != expected or min(issue["Line"], issue["Column"]) < 1:
            raise AssertionError(issue)
        results[case] = issue
        (root / relative).write_text(fixture.SOURCES[relative], encoding="utf8")
        session.analyze(root, [])
    return results


def must_reject(root, project, replacement):
    path = root / project / f"{project}.csproj"
    original = path.read_bytes()
    try:
        path.write_text(replacement, encoding="utf8")
        solution(root)
    except ValueError:
        return
    finally:
        path.write_bytes(original)
    raise AssertionError("Invalid project was accepted")


def invalid_inputs(root):
    domain = fixture.project_file("Domain")
    application = fixture.project_file("Application")
    cycle = '<ItemGroup><ProjectReference Include="../Application/Application.csproj" /></ItemGroup>'
    must_reject(root, "Domain", domain.replace("</Project>", cycle + "</Project>"))
    must_reject(root, "Domain", domain.replace("net10.0", "net9.0"))
    must_reject(root, "Application", application.replace("../Domain/", "../../Domain/"))
    must_reject(root, "Application", application.replace("ProjectReference", "PackageReference"))


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as temp, closing(Session(sys.argv[1:])) as worker:
        folder = Path(temp) / "Fixture"
        findings = diagnostics(folder, worker)
        invalid_inputs(folder)
        print(json.dumps(findings))
