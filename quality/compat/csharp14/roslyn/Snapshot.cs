using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.Json;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.Text;

namespace Compatibility;

internal static class Snapshot
{
    private sealed record Input(string Name, string Folder, string Language, bool Exe, bool Nullable,
        string[] Defines, string[] NoWarn, string[] References, string[] Sources, int Start, int End, bool Metadata);

    internal static void Run()
    {
        var input = ReadInput();
        if (!input.Metadata && (input.Start < 0 || input.End <= input.Start || input.End > input.Sources.Length))
        {
            throw new InvalidDataException("Invalid tree range");
        }
        using var inputs = new ResidentInputs();
        var references = input.References.Select(inputs.Open).ToArray();
        var trees = Parse(input);
        var compilation = CSharpCompilation.Create(input.Name, trees, references, Options(input));
        using var output = Console.OpenStandardOutput();
        if (input.Metadata)
        {
            var options = new Microsoft.CodeAnalysis.Emit.EmitOptions(metadataOnly: true, includePrivateMembers: false);
            if (!compilation.Emit(output, options: options).Success)
            {
                throw new InvalidDataException("Cannot refresh the project reference.");
            }
            return;
        }
        for (int i = input.Start; i < input.End; i++)
        {
            var model = compilation.GetSemanticModel(trees[i]);
            var diagnostics = model.GetDiagnostics();
            var graph = new SemanticGraph(input.Folder);
            graph.CollectTree(model);
            WriteRow(output, i, graph, diagnostics);
        }
    }

    private static Input ReadInput()
    {
        using var doc = JsonDocument.Parse(Console.OpenStandardInput());
        var obj = doc.RootElement;
        string[] List(string name) => obj.GetProperty(name).EnumerateArray()
            .Select(item => item.GetString()).ToArray();
        return new Input(obj.GetProperty("Name").GetString(), obj.GetProperty("Folder").GetString(),
            obj.GetProperty("Language").GetString(), obj.GetProperty("Exe").GetBoolean(),
            obj.GetProperty("Nullable").GetBoolean(), List("Defines"), List("NoWarn"),
            List("References"), List("Sources"), obj.GetProperty("Start").GetInt32(),
            obj.GetProperty("End").GetInt32(), obj.GetProperty("Metadata").GetBoolean());
    }

    private static void WriteRow(Stream output, int index, SemanticGraph graph, IEnumerable<Diagnostic> diagnostics)
    {
        using var writer = new Utf8JsonWriter(output);
        writer.WriteStartObject();
        writer.WriteNumber("i", index);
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

    private static List<SyntaxTree> Parse(Input input)
    {
        var version = input.Language switch
        {
            "12" => LanguageVersion.CSharp12,
            "14" => LanguageVersion.CSharp14,
            _ => throw new InvalidDataException("Invalid language version")
        };
        var options = new CSharpParseOptions(version, DocumentationMode.None, preprocessorSymbols: input.Defines);
        var trees = new List<SyntaxTree>(input.Sources.Length);
        foreach (var path in input.Sources)
        {
            using var stream = File.OpenRead(path);
            trees.Add(ResidentInputs.Parse(SourceText.From(stream, Encoding.UTF8), options, path));
        }
        return trees;
    }

    private static CSharpCompilationOptions Options(Input input) =>
        new(input.Exe ? OutputKind.ConsoleApplication : OutputKind.DynamicallyLinkedLibrary,
            concurrentBuild: false, warningLevel: 4,
            nullableContextOptions: input.Nullable ? NullableContextOptions.Enable : NullableContextOptions.Disable,
            specificDiagnosticOptions: input.NoWarn.ToDictionary(id => id, _ => ReportDiagnostic.Suppress));
}
