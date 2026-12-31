using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Text.Json;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;

namespace Compatibility;

internal static class Worker
{
    private sealed record Project(string Name, string[] Files, string[] References, bool Framework);
    private sealed record Finding(string Project, string Id, string File, int Line, int Column);

    private static readonly CSharpParseOptions Syntax = new(LanguageVersion.CSharp14);
    private static readonly CSharpCompilationOptions Library = new(OutputKind.DynamicallyLinkedLibrary);

    public static void Main(string[] args)
    {
        string[] libraries = args.Length == 2 ? ["System.Runtime.dll", "System.ComponentModel.dll"] : ["System.Runtime.dll"];
        var runtime = libraries.Select(name => MetadataReference.CreateFromFile(Path.Combine(args[0], name))).ToArray();
        var injection = args.Length == 2 ? MetadataReference.CreateFromFile(
            Path.Combine(args[1], "Microsoft.Extensions.DependencyInjection.Abstractions.dll")) : null;
        using var process = Process.GetCurrentProcess();
        Console.WriteLine("READY");
        while (Console.ReadLine() is string input)
        {
            Project[] projects = injection is null
                ? [new Project("Corpus", Directory.GetFiles(input, "*.cs").Order(StringComparer.Ordinal).ToArray(), [], false)]
                : JsonSerializer.Deserialize<Project[]>(input);
            var diagnostics = Analyze(projects, runtime, injection);
            process.Refresh();
            Console.WriteLine(JsonSerializer.Serialize(new
            {
                files = projects.Sum(p => p.Files.Length),
                projects = projects.Select(p => p.Name),
                errors = diagnostics.Select(d => d.Id).Order(StringComparer.Ordinal),
                diagnostics,
                rss_bytes = process.WorkingSet64
            }));
        }
    }

    private static List<Finding> Analyze(Project[] projects, MetadataReference[] runtime, MetadataReference injection)
    {
        var assemblies = new Dictionary<string, HashSet<MetadataReference>>(StringComparer.Ordinal);
        var findings = new List<Finding>();
        foreach (var project in projects)
        {
            var references = new HashSet<MetadataReference>(runtime);
            if (project.Framework)
            {
                references.Add(injection);
            }
            foreach (var name in project.References)
            {
                references.UnionWith(assemblies[name]);
            }
            var trees = project.Files.Select(path => CSharpSyntaxTree.ParseText(File.ReadAllText(path), Syntax, path));
            var compilation = CSharpCompilation.Create(project.Name, trees, references, Library);
            references.Add(compilation.ToMetadataReference());
            assemblies.Add(project.Name, references);
            foreach (var error in compilation.GetDiagnostics().Where(d => d.Severity == DiagnosticSeverity.Error))
            {
                var span = error.Location.GetLineSpan();
                findings.Add(new Finding(project.Name, error.Id, Path.GetFileName(span.Path),
                    span.StartLinePosition.Line + 1, span.StartLinePosition.Character + 1));
            }
        }
        return findings;
    }
}
