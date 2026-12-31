using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Text;
using System.Text.Json;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.Text;

namespace Compatibility;

internal static class Worker
{
    private sealed record Project(string Name, string[] Files, string[] References, bool Framework,
        string[] Hashes = null, string Folder = null);
    private sealed record Options(MetadataReference[] Runtime, MetadataReference Injection, bool Graph, bool Compact = false);
    private sealed record State(Project Input, Dictionary<string, SyntaxTree> Trees,
        HashSet<MetadataReference> Assemblies, List<Finding> Findings, SemanticGraph Graph);
    private sealed record Finding(string Project, string Id, string File, int Line, int Column,
        int CharacterColumn, string Severity, string Message);

    private static readonly CSharpParseOptions Syntax = new(LanguageVersion.CSharp14);
    private static readonly CSharpCompilationOptions Library = new(OutputKind.DynamicallyLinkedLibrary);

    public static void Main(string[] args)
    {
        if (args is ["--series", var scratch])
        {
            Snapshot.Series(scratch);
            return;
        }
        if (args is ["--snapshot"])
        {
            Snapshot.Run();
            return;
        }
        if (args is ["--choose"])
        {
            ChooseReferences();
            return;
        }
        if (args is ["--regex"])
        {
            Snapshot.GenerateRegex();
            return;
        }
        RunSession(args);
    }

    private static void RunSession(string[] args)
    {
        bool graph = args.Length == 3 && args[2] == "--graph";
        if (!graph && args.Length is not (1 or 2))
        {
            throw new ArgumentException("Expected REF_DIR [ASP_REF_DIR [--graph]]");
        }
        string[] libraries = args.Length >= 2 ? ["System.Runtime.dll", "System.ComponentModel.dll"] : ["System.Runtime.dll"];
        using var inputs = new ResidentInputs();
        var runtime = libraries.Select(name => inputs.Open(Path.Combine(args[0], name))).ToArray();
        var injection = args.Length >= 2 ? inputs.Open(
            Path.Combine(args[1], "Microsoft.Extensions.DependencyInjection.Abstractions.dll")) : null;
        using var process = Process.GetCurrentProcess();
        var options = new Options(runtime, injection, graph);
        var cache = new Dictionary<string, State>(StringComparer.Ordinal);
        Console.WriteLine("READY");
        while (Console.ReadLine() is string input)
        {
            Project[] projects = injection is null
                ? [new Project("Corpus", Directory.GetFiles(input, "*.cs").Order(StringComparer.Ordinal).ToArray(), [], false)]
                : JsonSerializer.Deserialize<Project[]>(input);
            // Clone only the reference compilation on large requests. Share the
            // syntax trees but do not pin the provider's diagnostic binding caches.
            var request = options with { Compact = graph && projects.Sum(p => p.Files.Length) >= 4000 };
            var rebuilt = new HashSet<string>(StringComparer.Ordinal);
            int parsed = 0;
            var current = new Dictionary<string, State>(StringComparer.Ordinal);
            foreach (var project in projects)
            {
                cache.TryGetValue(project.Name, out var previous);
                current.Add(project.Name, Resolve(project, previous, current, request, rebuilt, ref parsed));
            }
            cache = current;
            var diagnostics = current.Values.SelectMany(state => state.Findings).ToArray();
            process.Refresh();
            var report = new
            {
                files = projects.Sum(p => p.Files.Length),
                projects = projects.Select(p => p.Name),
                errors = diagnostics.Where(d => d.Severity == "Error").Select(d => d.Id).Order(StringComparer.Ordinal),
                diagnostics,
                rss_bytes = process.WorkingSet64
            };
            Console.WriteLine(!graph ? JsonSerializer.Serialize(report) :
                JsonSerializer.Serialize(new { report.files, report.projects, report.errors,
                    report.diagnostics, report.rss_bytes, rebuilt, parsed, relativePaths = true,
                    edges = current.Values.SelectMany(state => state.Graph.Items) }));
        }
    }

    private static void ChooseReferences()
    {
        using var input = Console.OpenStandardInput();
        var candidates = JsonSerializer.Deserialize<string[][]>(input)
            ?? throw new InvalidDataException("Expected reference candidate groups.");
        var selected = candidates.Select(HighestVersion).ToArray();
        using var output = Console.OpenStandardOutput();
        JsonSerializer.Serialize(output, selected);
    }

    private static string HighestVersion(string[] candidates)
    {
        Version bestVersion = null;
        string bestPath = null;
        foreach (var path in candidates ?? [])
        {
            if (path is null || !Path.IsPathFullyQualified(path))
            {
                throw new InvalidDataException("Expected a fully qualified reference path.");
            }
            var version = AssemblyName.GetAssemblyName(path).Version
                ?? throw new InvalidDataException("Missing assembly version.");
            if (bestVersion is null || version > bestVersion)
            {
                bestVersion = version;
                bestPath = path;
            }
        }
        return bestPath ?? throw new InvalidDataException("Empty reference candidate group.");
    }

    // The validated ProjectReference graph arrives in topological order.
    private static State Resolve(Project project, State previous, Dictionary<string, State> current,
        Options options, HashSet<string> rebuilt,
        ref int parsed)
    {
        var (runtime, injection, graph, compact) = options;
        if (!graph || project.Hashes == null || previous?.Input.Hashes == null)
        {
            previous = null;
        }
        if (previous != null && !project.References.Any(rebuilt.Contains)
            && project.Files.SequenceEqual(previous.Input.Files)
            && project.Hashes.SequenceEqual(previous.Input.Hashes))
        {
            return previous;
        }
        rebuilt.Add(project.Name);
        var references = new HashSet<MetadataReference>(runtime);
        if (project.Framework)
        {
            references.Add(injection);
        }
        foreach (var name in project.References)
        {
            references.UnionWith(current[name].Assemblies);
        }
        var trees = ReadTrees(project, previous, ref parsed);
        var compilation = CSharpCompilation.Create(project.Name, trees.Values, references, Library);
        string folder = project.Folder ?? Path.GetDirectoryName(project.Files[0]);
        var edges = graph ? new SemanticGraph(folder) : null;
        edges?.Collect(compilation, project.References);
        references.Add((compact ? compilation.Clone() : compilation).ToMetadataReference());
        var findings = compilation.GetDiagnostics().Where(d => d.Severity == DiagnosticSeverity.Error
                || (graph && d.Severity == DiagnosticSeverity.Warning))
            .Select(d => Describe(project.Name, folder, d)).ToList();
        return new State(project, trees, references, findings, edges);
    }

    private static Dictionary<string, SyntaxTree> ReadTrees(Project project, State previous, ref int parsed)
    {
        var trees = new Dictionary<string, SyntaxTree>(StringComparer.Ordinal);
        var known = previous?.Input.Files.Zip(previous.Input.Hashes)
            .ToDictionary(pair => pair.First, pair => pair.Second, StringComparer.Ordinal);
        for (int i = 0; i < project.Files.Length; i++)
        {
            string path = project.Files[i];
            if (known != null && known.TryGetValue(path, out string hash) && hash == project.Hashes[i])
            {
                trees.Add(path, previous.Trees[path]);
                continue;
            }
            var text = File.ReadAllText(path);
            trees.Add(path, project.Files.Length >= 512
                ? ResidentInputs.Parse(SourceText.From(text), Syntax, path)
                : CSharpSyntaxTree.ParseText(text, Syntax, path));
            parsed++;
        }
        return trees;
    }

    private static Finding Describe(string project, string folder, Diagnostic diagnostic)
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
        return new Finding(project, diagnostic.Id, location.IsInSource ? SemanticGraph.Relative(folder, span.Path) : "",
            location.IsInSource ? start.Line + 1 : 0, location.IsInSource ? start.Character + 1 : 0,
            characterColumn, diagnostic.Severity.ToString(), diagnostic.GetMessage(System.Globalization.CultureInfo.InvariantCulture));
    }
}
