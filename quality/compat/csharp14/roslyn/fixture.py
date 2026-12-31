"""Generate synthetic .NET 10 libraries or check fresh copies against the offline SDK."""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile

PROJECTS = {
    "Domain": (),
    "Infrastructure": ("Domain",),
    "Application": ("Domain",),
    "Composition": ("Domain", "Infrastructure", "Application"),
}

SOURCES = {
    "Domain/IPriceCatalog.cs": """namespace Domain;

public interface IPriceCatalog
{
    decimal GetPrice();
}
""",
    "Infrastructure/PriceCatalog.cs": """using Domain;

namespace Infrastructure;

public sealed class PriceCatalog : IPriceCatalog
{
    public decimal GetPrice() => 12m;
}
""",
    "Application/PriceService.cs": """using Domain;

namespace Application;

public sealed class PriceService(IPriceCatalog catalog)
{
    public decimal Total(int quantity) => catalog.GetPrice() * quantity;
}
""",
    "Composition/Registration.cs": """using Application;
using Domain;
using Infrastructure;
using Microsoft.Extensions.DependencyInjection;

namespace Composition;

public static class Registration
{
    public static IServiceCollection Register(IServiceCollection services)
    {
        services.AddScoped<IPriceCatalog, PriceCatalog>();
        return services.AddScoped<PriceService>();
    }
}
""",
}

MUTATIONS = {"di": "CS0311", "api": "CS1061", "internal": "CS0122"}
EDITS = {
    "di": ("Composition/Registration.cs", "IPriceCatalog, PriceCatalog", "IPriceCatalog, PriceService"),
    "api": ("Application/PriceService.cs", "catalog.GetPrice()", "catalog.GetCost()"),
    "internal": ("Infrastructure/PriceCatalog.cs", "public sealed", "internal sealed"),
}


def project_file(name):
    items = [f'    <ProjectReference Include="../{ref}/{ref}.csproj" />'
             for ref in PROJECTS[name]]
    if name == "Composition":
        items.append('    <FrameworkReference Include="Microsoft.AspNetCore.App" />')
    lines = ['<Project Sdk="Microsoft.NET.Sdk">', '  <PropertyGroup>',
             '    <TargetFramework>net10.0</TargetFramework>', '  </PropertyGroup>']
    if items:
        lines.extend(['  <ItemGroup>', *items, '  </ItemGroup>'])
    return "\n".join([*lines, "</Project>", ""])


def generate(root: Path, extra_file_count: int = 0):
    if extra_file_count < 0:
        raise ValueError("Extra file count must be nonnegative")
    root.mkdir(mode=0o700)
    solution = ["<Solution>"]
    for name in PROJECTS:
        (root / name).mkdir()
        path = f"{name}/{name}.csproj"
        (root / path).write_text(project_file(name), encoding="utf8")
        solution.append(f'  <Project Path="{path}" />')
    (root / "Sample.slnx").write_text("\n".join([*solution, "</Solution>", ""]), encoding="utf8")
    for path, source in SOURCES.items():
        (root / path).write_text(source, encoding="utf8")
    names = tuple(PROJECTS)
    for i in range(extra_file_count):
        name = names[i % len(names)]
        source = f"namespace {name};\n\npublic sealed record Item{i}(decimal Value);\n"
        (root / name / f"Item{i}.cs").write_text(source, encoding="utf8")


def mutate(root: Path, case: str):
    path, before, after = EDITS[case]
    source = (root / path).read_text(encoding="utf8")
    if source != SOURCES[path] or source.count(before) != 1:
        raise ValueError("Mutation requires a pristine generated fixture")
    (root / path).write_text(source.replace(before, after), encoding="utf8")


def build(folder, config, expected):
    env = {
        "PATH": os.environ["PATH"],
        "HOME": str(folder),
        "DOTNET_CLI_HOME": str(folder),
        "DOTNET_CLI_TELEMETRY_OPTOUT": "1",
        "DOTNET_NOLOGO": "1",
        "DOTNET_CLI_UI_LANGUAGE": "en-US",
        "DOTNET_CLI_WORKLOAD_UPDATE_NOTIFY_DISABLE": "1",
        "NUGET_PACKAGES": str(folder / "packages"),
        "TMPDIR": str(folder)
    }
    command = ["dotnet", "build", "Sample.slnx", "--configfile", str(config),
               "--artifacts-path", str(folder / "artifacts"), "--disable-build-servers",
               "-m:1", "-p:NuGetAudit=false", "-p:ImportDirectoryBuildProps=false",
               "-p:ImportDirectoryBuildTargets=false", "-p:ImportDirectoryPackagesProps=false"]
    result = subprocess.run(command, cwd=folder, env=env, stdout=subprocess.PIPE,
                            stderr=subprocess.STDOUT, text=True, timeout=120, check=False)
    # The MSBuild failure summary repeats every diagnostic.
    errors = re.findall(r"\berror (\w+):", result.stdout.partition("Build FAILED.")[0])
    if result.returncode != int(bool(expected)) or errors != expected:
        raise RuntimeError(result.stdout)
    return errors


def verify(count):
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        config = root / "NuGet.Config"
        config.write_text("<configuration><packageSources><clear/></packageSources></configuration>",
                          encoding="utf8")
        results = {}
        for case in ["clean", *MUTATIONS]:
            folder = root / case
            generate(folder, count)
            if case in MUTATIONS:
                mutate(folder, case)
            results[case] = build(folder, config, [MUTATIONS[case]] if case in MUTATIONS else [])
        return results


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--verify", nargs="?", const=0, type=int, metavar="COUNT")
    mode.add_argument("destination", nargs="?", type=Path)
    parser.add_argument("count", nargs="?", type=int)
    args = parser.parse_args()
    if args.verify is not None:
        if args.count is not None:
            parser.error("--verify accepts only an optional file count")
        print(json.dumps(verify(args.verify)))
    else:
        generate(args.destination, args.count or 0)
