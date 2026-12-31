using System;
using System.Collections.Generic;
using System.IO;
using System.Reflection.PortableExecutable;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.Text;

namespace Compatibility;

// Keep immutable reference files open for exactly one compilation session.
// Roslyn can page metadata on demand rather than copying each PE up front.
internal sealed class ResidentInputs : IDisposable
{
    private readonly List<AssemblyMetadata> assemblies = [];

    internal PortableExecutableReference Open(string path)
    {
        var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read, bufferSize: 1);
        try
        {
            var module = ModuleMetadata.CreateFromStream(stream, PEStreamOptions.Default);
            var assembly = AssemblyMetadata.Create(module);
            assemblies.Add(assembly);
            return assembly.GetReference(filePath: path);
        }
        catch
        {
            stream.Dispose();
            throw;
        }
    }

    internal static SyntaxTree Parse(SourceText source, CSharpParseOptions options, string path)
    {
        var tree = CSharpSyntaxTree.ParseText(source, options, path);
        // Preserve tokens, trivia, diagnostics and encoding. Recover text from
        // the immutable root only when a diagnostic actually needs it.
        return CSharpSyntaxTree.Create(tree.GetCompilationUnitRoot(), options, path, source.Encoding);
    }

    public void Dispose()
    {
        foreach (var assembly in assemblies)
        {
            assembly.Dispose();
        }
        assemblies.Clear();
    }
}
