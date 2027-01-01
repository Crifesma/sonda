using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Xml;
using System.Xml.Linq;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;

namespace Compatibility;

internal sealed class SemanticGraph(string projectFolder)
{
    internal sealed record Edge(string source, string target, string kind, string file, int line);
    internal List<Edge> Items { get; } = [];
    private ISymbol previousSource;
    private string previousKey;
    private string previousPath;
    private string relativePath;

    internal void Collect(CSharpCompilation compilation, string[] references)
    {
        string project = compilation.AssemblyName;
        if (references.Length != 0)
        {
            ProjectEdges(project, projectFolder, references);
        }
        foreach (var tree in compilation.SyntaxTrees)
        {
            CollectTree(compilation.GetSemanticModel(tree));
        }
    }

    internal void CollectTree(SemanticModel model)
    {
        foreach (var node in model.SyntaxTree.GetRoot().DescendantNodes())
        {
            CollectNode(model, node);
        }
        // A retained legacy graph must not keep the compilation alive.
        previousSource = null;
        previousKey = null;
    }

    private void ProjectEdges(string project, string folder, string[] references)
    {
        using var reader = XmlReader.Create(Path.Combine(folder, project + ".csproj"));
        var xml = XDocument.Load(reader, LoadOptions.SetLineInfo);
        foreach (var item in xml.Descendants("ProjectReference"))
        {
            string path = item.Attribute("Include").Value.Replace('\\', '/');
            string target = Path.GetFileNameWithoutExtension(path);
            if (!references.Contains(target, StringComparer.Ordinal))
            {
                throw new InvalidDataException("Project reference changed during analysis.");
            }
            Items.Add(new Edge("project:" + project, "project:" + target, "project",
                $"{project}/{project}.csproj", ((IXmlLineInfo)item).LineNumber));
        }
    }

    private void CollectNode(SemanticModel model, SyntaxNode node)
    {
        switch (node)
        {
            case TypeDeclarationSyntax type when type.BaseList != null ||
                type.ParameterList?.Parameters.Any(p => p.Type is not PredefinedTypeSyntax) == true:
                var owner = model.GetDeclaredSymbol(type);
                if (type.BaseList != null)
                {
                    foreach (var parent in type.BaseList.Types)
                    {
                        var symbol = model.GetTypeInfo(parent.Type).Type;
                        if (symbol?.TypeKind == TypeKind.Interface)
                        {
                            Add(owner, symbol, "implements", parent);
                        }
                    }
                }
                Injects(model, owner, type.ParameterList);
                break;
            case ConstructorDeclarationSyntax ctor:
                Injects(model, model.GetDeclaredSymbol(ctor)?.ContainingType, ctor.ParameterList);
                break;
            case MethodDeclarationSyntax method:
                var declared = model.GetDeclaredSymbol(method);
                Add(declared?.ContainingType, declared, "contains", method);
                break;
            case InvocationExpressionSyntax call:
                Invocation(model, call);
                break;
        }
    }

    private void Injects(SemanticModel model, INamedTypeSymbol owner, ParameterListSyntax parameters)
    {
        if (parameters == null)
        {
            return;
        }
        foreach (var parameter in parameters.Parameters)
        {
            Add(owner, model.GetDeclaredSymbol(parameter)?.Type, "injects", parameter);
        }
    }

    private void Invocation(SemanticModel model, InvocationExpressionSyntax call)
    {
        if (model.GetSymbolInfo(call).Symbol is not IMethodSymbol method)
        {
            return;
        }
        if (method.Name is "AddScoped" or "AddTransient" or "AddSingleton"
            && method.ContainingAssembly.Name == "Microsoft.Extensions.DependencyInjection.Abstractions"
            && method.ContainingType.ToDisplayString() == "Microsoft.Extensions.DependencyInjection.ServiceCollectionServiceExtensions"
            && method.TypeArguments is [var service, var implementation]
            && service.TypeKind == TypeKind.Interface
            && model.Compilation.ClassifyConversion(implementation, service).IsImplicit)
        {
            Add(implementation, service, "registers", call);
        }
        else if (InSource(method.ReducedFrom ?? method)
            && model.GetEnclosingSymbol(call.SpanStart) is IMethodSymbol { MethodKind: MethodKind.Ordinary } caller)
        {
            Add(caller, method.ReducedFrom ?? method, "calls", call);
        }
    }

    internal static string Relative(string folder, string path) =>
        Path.GetRelativePath(folder, path).Replace('\\', '/');

    private static bool InSource(ISymbol symbol) => symbol?.Locations.Any(l => l.IsInSource) == true;

    private static string Key(ISymbol symbol) =>
        symbol.ContainingAssembly.Name + "::" +
        symbol.OriginalDefinition.ToDisplayString(SymbolDisplayFormat.CSharpErrorMessageFormat);

    private void Add(ISymbol source, ISymbol target, string kind, SyntaxNode evidence)
    {
        if (!InSource(source) || !InSource(target))
        {
            return;
        }
        var span = evidence.GetLocation().GetLineSpan();
        if (previousPath != span.Path)
        {
            previousPath = span.Path;
            relativePath = Path.Join(Path.GetFileName(projectFolder), Relative(projectFolder, span.Path)).Replace('\\', '/');
        }
        if (!ReferenceEquals(previousSource, source))
        {
            previousSource = source;
            previousKey = Key(source);
        }
        Items.Add(new Edge(previousKey, Key(target), kind, relativePath, span.StartLinePosition.Line + 1));
    }
}
