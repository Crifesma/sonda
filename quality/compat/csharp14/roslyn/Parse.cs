using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Text.Json;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;

namespace Compatibility;

internal static class Program
{
    public static void Main(string[] args)
    {
        string[] sources = Directory.GetFiles(args.Single(), "*.cs")
            .OrderBy(path => path, StringComparer.Ordinal)
            .Select(File.ReadAllText)
            .ToArray();
        if (sources.Length == 0)
        {
            throw new InvalidOperationException("No C# sources in the corpus.");
        }

        var options = new CSharpParseOptions(LanguageVersion.CSharp14);
        int ParseCorpus()
        {
            int errors = 0;
            foreach (string source in sources)
            {
                var root = CSharpSyntaxTree.ParseText(source, options).GetRoot();
                errors += root.GetDiagnostics().Count(d => d.Severity == DiagnosticSeverity.Error);
            }
            return errors;
        }

        int expected = ParseCorpus();
        var samples = new double[31];
        for (int i = 0; i < samples.Length; i++)
        {
            long start = Stopwatch.GetTimestamp();
            int errors = ParseCorpus();
            samples[i] = Stopwatch.GetElapsedTime(start).TotalMilliseconds;
            if (errors != expected)
            {
                throw new InvalidOperationException("Inconsistent syntax error count.");
            }
        }

        Console.WriteLine(JsonSerializer.Serialize(new
        {
            files = sources.Length,
            errors = expected,
            median_ms = samples.Order().ElementAt(samples.Length / 2),
            samples_ms = samples
        }));
    }
}
