using System;
using System.Collections.Generic;
using System.IO;
using System.Diagnostics;
using System.Linq;
using System.Reflection;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.Text;

namespace Compatibility;

internal static class Snapshot
{
    private const string RegexGeneratorHash = "FF328569425DE9D7D2620A70B188154FACB8EA14078D55F30E2927FD4A0B934F";
    private sealed record Input(string Name, string Folder, string Language, bool Exe, bool Nullable,
        string[] Defines, string[] NoWarn, string[] References, string[] Sources, int Start, int End, bool Metadata, bool EmitReference);

    internal static void Series(string scratch)
    {
        using var control = Console.OpenStandardInput();
        long previous = 0;
        int mode;
        while ((mode = control.ReadByte()) >= 0)
        {
            ProcessOne(scratch, mode);
            long current = Environment.WorkingSet;
            if (ShouldRetire(previous, current))
            {
                File.Create(Path.Combine(scratch, "retire")).Dispose();
            }
            previous = current;
            File.Move(Path.Combine(scratch, "pending"), Path.Combine(scratch, "reply"));
        }
    }

    // The first sample includes runtime startup, not repeatable request growth.
    private static bool ShouldRetire(long previous, long current)
    {
        const long limit = 175L * 1024 * 1024;
        long growth = previous == 0 ? 0 : Math.Max(0, current - previous);
        return current > limit || growth > limit - current;
    }

    private static void ProcessOne(string scratch, int mode)
    {
        using var source = File.OpenRead(Path.Combine(scratch, "request"));
        using var output = File.Create(Path.Combine(scratch, "pending"));
        if (mode == 's') Run(source, output, scratch);
        else if (mode == 'r') GenerateRegex(source, output);
        else throw new InvalidDataException("Unknown snapshot request.");
    }

    internal static void Run() => Run(Console.OpenStandardInput(), Console.OpenStandardOutput());

    private sealed class Phases
    {
        private long previous = Stopwatch.GetTimestamp();
        private readonly long[] ticks = new long[5];

        public void Restart() => previous = Stopwatch.GetTimestamp();

        public void Record(int phase)
        {
            long now = Stopwatch.GetTimestamp();
            ticks[phase] += now - previous;
            previous = now;
        }

        public void Write(Utf8JsonWriter writer)
        {
            writer.WriteStartArray("phase_us");
            foreach (long value in ticks)
                writer.WriteNumberValue((long)Stopwatch.GetElapsedTime(0, value).TotalMicroseconds);
            writer.WriteEndArray();
        }
    }

    private static void Run(Stream source, Stream output, string scratch = null)
    {
        var phases = Environment.GetEnvironmentVariable("QUALITY_TIMINGS") == "1" ? new Phases() : null;
        var input = ReadInput(source);
        if (!input.Metadata && (input.Start < 0 || input.End <= input.Start || input.End > input.Sources.Length))
        {
            throw new InvalidDataException("Invalid tree range");
        }
        using var inputs = new ResidentInputs();
        var trees = Parse(input, ParseOptions(input), phases);
        var compilation = Compile(input, trees, inputs);
        phases?.Record(2);

        if (input.Metadata)
        {
            WriteReference(compilation, output);
            return;
        }
        for (int i = input.Start; i < input.End; i++)
        {
            var model = compilation.GetSemanticModel(trees[i]);
            var diagnostics = model.GetDiagnostics();
            phases?.Record(3);
            var graph = new SemanticGraph(input.Folder);
            graph.CollectTree(model);
            phases?.Record(4);
            WriteRow(output, i, graph, diagnostics, i + 1 == input.End ? phases : null);
            phases?.Restart();
        }
        // Only a complete small-project request can publish a companion.
        if (scratch != null && input.EmitReference && input.Start == 0 && input.End == trees.Count)
        {
            using var reference = File.Open(Path.Combine(scratch, "reference.dll"), FileMode.CreateNew, FileAccess.Write);
            WriteReference(compilation, reference);
        }
    }

    private static void WriteReference(CSharpCompilation compilation, Stream output)
    {
        var options = new Microsoft.CodeAnalysis.Emit.EmitOptions(metadataOnly: true, includePrivateMembers: false);
        if (!compilation.Emit(output, options: options).Success)
        {
            throw new InvalidDataException("Cannot refresh the project reference.");
        }
    }

    internal static void GenerateRegex() => GenerateRegex(Console.OpenStandardInput(), Console.OpenStandardOutput());

    private static void GenerateRegex(Stream source, Stream output)
    {
        var input = ReadInput(source);
        if (input.Metadata || input.Start != 0 || input.End != 0)
        {
            throw new InvalidDataException("Invalid regex generation request.");
        }
        var generator = LoadRegexGenerator();
        using var inputs = new ResidentInputs();
        var options = ParseOptions(input);
        var compilation = Compile(input, Parse(input, options), inputs);
        var result = CSharpGeneratorDriver.Create([generator.AsSourceGenerator()], parseOptions: options)
            .RunGenerators(compilation).GetRunResult();
        if (result.Diagnostics.Any(d => d.Severity == DiagnosticSeverity.Error)
            || result.Results.Any(r => r.Exception is not null))
        {
            throw new InvalidDataException("Regex source generation failed.");
        }

        JsonSerializer.Serialize(output, result.GeneratedTrees.Select(tree => tree.GetText().ToString()));
    }

    private static IIncrementalGenerator LoadRegexGenerator()
    {
        string folder = Path.GetDirectoryName(typeof(Snapshot).Assembly.Location);
        var image = File.ReadAllBytes(Path.Combine(folder, "Regex.dll"));
        if (!Convert.ToHexString(SHA256.HashData(image)).Equals(RegexGeneratorHash, StringComparison.Ordinal))
        {
            throw new InvalidDataException("Unrecognized regex generator.");
        }
        // Load exactly the bytes checked above, not a second read of the path.
        var type = Assembly.Load(image).GetType("System.Text.RegularExpressions.Generator.RegexGenerator", throwOnError: true);
        return (IIncrementalGenerator)Activator.CreateInstance(type);
    }

    private static CSharpCompilation Compile(Input input, List<SyntaxTree> trees, ResidentInputs inputs) =>
        CSharpCompilation.Create(input.Name, trees, input.References.Select(inputs.Open), Options(input));

    private static Input ReadInput(Stream source)
    {
        using var doc = JsonDocument.Parse(source);
        var obj = doc.RootElement;
        string[] List(string name) => obj.GetProperty(name).EnumerateArray()
            .Select(item => item.GetString()).ToArray();
        return new Input(obj.GetProperty("Name").GetString(), obj.GetProperty("Folder").GetString(),
            obj.GetProperty("Language").GetString(), obj.GetProperty("Exe").GetBoolean(),
            obj.GetProperty("Nullable").GetBoolean(), List("Defines"), List("NoWarn"),
            List("References"), List("Sources"), obj.GetProperty("Start").GetInt32(),
            obj.GetProperty("End").GetInt32(), obj.GetProperty("Metadata").GetBoolean(),
            obj.TryGetProperty("EmitReference", out var emit) && emit.GetBoolean());
    }

    private static void WriteRow(Stream output, int index, SemanticGraph graph, IEnumerable<Diagnostic> diagnostics, Phases phases)
    {
        using var writer = new Utf8JsonWriter(output);
        writer.WriteStartObject();
        writer.WriteNumber("i", index);
        phases?.Write(writer);
        writer.WriteStartArray("edges");
        foreach (var edge in graph.Items)
        {
            writer.WriteStartObject();
            writer.WriteString("source", edge.source);
            writer.WriteString("target", edge.target);
            writer.WriteString("kind", edge.kind);
            writer.WriteString("file", edge.file);
            writer.WriteNumber("line", edge.line);
            writer.WriteEndObject();
        }
        writer.WriteEndArray();
        writer.WriteStartArray("diagnostics");
        foreach (var item in diagnostics.Where(d => d.Severity is DiagnosticSeverity.Warning or DiagnosticSeverity.Error))
        {
            writer.WriteStartObject();
            writer.WriteString("Id", item.Id);
            writer.WriteString("Severity", item.Severity.ToString());
            writer.WriteNumber("Line", item.Location.GetLineSpan().StartLinePosition.Line + 1);
            writer.WriteString("Message", item.GetMessage());
            writer.WriteEndObject();
        }
        writer.WriteEndArray();
        writer.WriteEndObject();
        writer.Flush();
        output.WriteByte(10);
    }

    private static CSharpParseOptions ParseOptions(Input input)
    {
        var version = input.Language switch
        {
            "12" => LanguageVersion.CSharp12,
            "14" => LanguageVersion.CSharp14,
            _ => throw new InvalidDataException("Invalid language version")
        };
        return new CSharpParseOptions(version, DocumentationMode.None, preprocessorSymbols: input.Defines);
    }

    private static List<SyntaxTree> Parse(Input input, CSharpParseOptions options, Phases phases = null)
    {
        var trees = new List<SyntaxTree>(input.Sources.Length);
        foreach (var path in input.Sources)
        {
            using var stream = File.OpenRead(path);
            var text = SourceText.From(stream, Encoding.UTF8);
            phases?.Record(0);
            trees.Add(ResidentInputs.Parse(text, options, path));
            phases?.Record(1);
        }
        return trees;
    }

    private static CSharpCompilationOptions Options(Input input) =>
        new(input.Exe ? OutputKind.ConsoleApplication : OutputKind.DynamicallyLinkedLibrary,
            concurrentBuild: false, warningLevel: 4,
            nullableContextOptions: input.Nullable ? NullableContextOptions.Enable : NullableContextOptions.Disable,
            specificDiagnosticOptions: input.NoWarn.ToDictionary(id => id, _ => ReportDiagnostic.Suppress));
}
