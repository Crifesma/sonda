using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Text.Json;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;

namespace Compatibility;

internal static class Worker
{
    public static void Main(string[] args)
    {
        var runtime = MetadataReference.CreateFromFile(Path.Combine(args.Single(), "System.Runtime.dll"));
        var syntax = new CSharpParseOptions(LanguageVersion.CSharp14);
        var library = new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary);
        using var process = Process.GetCurrentProcess();
        Console.WriteLine("READY");
        while (Console.ReadLine() is string folder)
        {
            var trees = Directory.GetFiles(folder, "*.cs")
                .OrderBy(path => path, StringComparer.Ordinal)
                .Select(path => CSharpSyntaxTree.ParseText(File.ReadAllText(path), syntax, path))
                .ToArray();
            var compilation = CSharpCompilation.Create("Corpus", trees, [runtime], library);
            var errors = compilation.GetDiagnostics()
                .Where(d => d.Severity == DiagnosticSeverity.Error)
                .Select(d => d.Id)
                .Order(StringComparer.Ordinal)
                .ToArray();
            process.Refresh();
            Console.WriteLine(JsonSerializer.Serialize(new
            {
                files = trees.Length,
                errors,
                rss_bytes = process.WorkingSet64
            }));
        }
    }
}
