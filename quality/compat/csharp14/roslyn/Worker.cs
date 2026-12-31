using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.Json;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;

namespace Compatibility;

internal static class Worker
{
    private sealed record Project(string Name, string[] Files, string[] References, bool Framework);
    private sealed record Finding(string Project, string Id, string File, int Line, int Column,
        int CharacterColumn, string Severity, string Message);

    private static readonly CSharpParseOptions Syntax = new(LanguageVersion.CSharp14);
    private static readonly CSharpCompilationOptions Library = new(OutputKind.DynamicallyLinkedLibrary);

    public static void Main(string[] args)
    {
        bool graph = args.Length == 3 && args[2] == "--graph";
        if (!graph && args.Length is not (1 or 2))
        {
            throw new ArgumentException("Expected REF_DIR [ASP_REF_DIR [--graph]]");
        }
        string[] libraries = args.Length >= 2 ? ["System.Runtime.dll", "System.ComponentModel.dll"] : ["System.Runtime.dll"];
        var runtime = libraries.Select(name => MetadataReference.CreateFromFile(Path.Combine(args[0], name))).ToArray();
        var injection = args.Length >= 2 ? MetadataReference.CreateFromFile(
            Path.Combine(args[1], "Microsoft.Extensions.DependencyInjection.Abstractions.dll")) : null;
        using var process = Process.GetCurrentProcess();
        Console.WriteLine("READY");
        while (Console.ReadLine() is string input)
        {
            Project[] projects = injection is null
                ? [new Project("Corpus", Directory.GetFiles(input, "*.cs").Order(StringComparer.Ordinal).ToArray(), [], false)]
                : JsonSerializer.Deserialize<Project[]>(input);
            var edges = graph ? new SemanticGraph() : null;
            var diagnostics = Analyze(projects, runtime, injection, edges);
            process.Refresh();
            var report = new
            {
                files = projects.Sum(p => p.Files.Length),
                projects = projects.Select(p => p.Name),
                errors = diagnostics.Where(d => d.Severity == "Error").Select(d => d.Id).Order(StringComparer.Ordinal),
                diagnostics,
                rss_bytes = process.WorkingSet64
            };
            Console.WriteLine(edges is null ? JsonSerializer.Serialize(report) :
                JsonSerializer.Serialize(new { report.files, report.projects, report.errors,
                    report.diagnostics, report.rss_bytes, edges = edges.Items }));
        }
    }

    private static List<Finding> Analyze(Project[] projects, MetadataReference[] runtime, MetadataReference injection, SemanticGraph edges)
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
            edges?.Collect(compilation, project.Files[0], project.References);
            references.Add(compilation.ToMetadataReference());
            assemblies.Add(project.Name, references);
            foreach (var error in compilation.GetDiagnostics().Where(d => d.Severity == DiagnosticSeverity.Error
                || (edges != null && d.Severity == DiagnosticSeverity.Warning)))
            {
                findings.Add(Describe(project.Name, error));
            }
        }
        return findings;
    }

    private static Finding Describe(string project, Diagnostic diagnostic)
    {
        var location = diagnostic.Location;
        var span = location.GetLineSpan();
        var start = span.StartLinePosition;
        int characterColumn = 0;
        if (location.IsInSource)
        {
            var line = location.SourceTree.GetText().Lines[start.Line].ToString();
            characterColumn = line[..start.Character].EnumerateRunes().Count() + 1;
        }
        return new Finding(project, diagnostic.Id, Path.GetFileName(span.Path) ?? "",
            location.IsInSource ? start.Line + 1 : 0, location.IsInSource ? start.Character + 1 : 0,
            characterColumn, diagnostic.Severity.ToString(), diagnostic.GetMessage(System.Globalization.CultureInfo.InvariantCulture));
    }
}
