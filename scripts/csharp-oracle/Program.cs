// Uses the .NET SDK's compiler, not the grammar being checked. Writes to an empty scratch dir only.
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;

static string ActiveSource(string text, string[] symbols)
{
    // Evaluate conditional compilation with Roslyn, not the parser under test.
    // Keep offsets stable and don't change a single active token.
    var options = new CSharpParseOptions(preprocessorSymbols: symbols);
    var tree = CSharpSyntaxTree.ParseText(text, options);
    var chars = text.ToCharArray();
    foreach (var trivia in tree.GetRoot().DescendantTrivia())
    {
        if (!(trivia.IsDirective || trivia.IsKind(SyntaxKind.DisabledTextTrivia))) continue;
        for (int i = trivia.FullSpan.Start; i < trivia.FullSpan.End; ++i)
            if (chars[i] != '\n' && chars[i] != '\r') chars[i] = ' ';

        // An erased #endif between an attribute and its declaration would
        // introduce a blank line that was never present in the source.
        if (trivia.IsDirective)
        {
            int at = trivia.SpanStart;
            chars[at] = chars[at + 1] = '/';
        }
    }
    return new string(chars);
}

static IEnumerable<SyntaxNode> Targets(string source)
{
    var tree = CSharpSyntaxTree.ParseText(source);
    var errors = tree.GetDiagnostics().Where(d => d.Severity == DiagnosticSeverity.Error);
    if (errors.Any()) throw new Exception(string.Join("\n", errors));
    return tree.GetRoot().DescendantNodes().Where(n => n is MethodDeclarationSyntax
        or ConstructorDeclarationSyntax or LocalFunctionStatementSyntax);
}
static SyntaxNode Body(SyntaxNode n) => n switch
{
    BaseMethodDeclarationSyntax m => (SyntaxNode)m.Body ?? m.ExpressionBody?.Expression ?? n,
    LocalFunctionStatementSyntax f => (SyntaxNode)f.Body ?? f.ExpressionBody?.Expression ?? n,
    _ => n
};
static string Site(SyntaxNode node)
{
    static string Parameters(ParameterListSyntax list) =>
        "(" + string.Join(",", list.Parameters.Select(p => p.Type?.ToString())) + ")";
    static string Part(SyntaxNode n) => n switch
    {
        BaseNamespaceDeclarationSyntax ns => ns.Name.ToString(),
        BaseTypeDeclarationSyntax t => t.Identifier.Text,
        MethodDeclarationSyntax m => m.Identifier.Text + Parameters(m.ParameterList),
        ConstructorDeclarationSyntax c => "<init>" + Parameters(c.ParameterList),
        LocalFunctionStatementSyntax f => f.Identifier.Text + Parameters(f.ParameterList),
        _ => null
    };
    return string.Join(".", node.AncestorsAndSelf().Reverse().Select(Part).OfType<string>());
}
static string Hash(string bytes) => "sha256:" + Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(bytes))).ToLowerInvariant();
if (args.Length is < 2 or > 3) throw new ArgumentException("Expected: <source> <scratch> [symbols]");
var src = Path.GetFullPath(args[0]);
var output = Path.GetFullPath(args[1]);
if (Directory.Exists(output)) throw new IOException("Use a new empty output path.");
Directory.CreateDirectory(output);
File.WriteAllText(Path.Combine(output, "aristo.toml"), "[telemetry]\nenabled=false\n");
var expected = new Dictionary<string, object>();
var options = new EnumerationOptions
{
    RecurseSubdirectories = true,
    AttributesToSkip = FileAttributes.ReparsePoint,
    IgnoreInaccessible = false
};
var files = Directory.EnumerateFiles(src, "*.cs", options).Order().ToArray();
foreach (var path in files)
{
    string original = File.ReadAllText(path);
    if (args.Length == 3) original = ActiveSource(original, args[2].Split(';', StringSplitOptions.RemoveEmptyEntries));
    string file = Path.GetRelativePath(src, path);
    var nodes = Targets(original).ToArray();
    var probe = new StringBuilder(original);
    int start = expected.Count;
    for (int i = nodes.Length - 1; i >= 0; --i)
    {
        var id = $"probe_{start + i}";
        probe.Insert(nodes[i].SpanStart, $"\n// @aristo intent(\"{id}\", id = \"{id}\", verify = \"test\")\n/// Compiler probe\n");
    }
    var injected = probe.ToString();
    var reparsed = Targets(injected).ToArray();
    if (reparsed.Length != nodes.Length) throw new Exception("injection changed syntax");
    for (int i = 0; i < nodes.Length; i++)
    {
        var node = reparsed[i];
        var id = $"probe_{start + i}";
        var body = Body(node);
        int line = node.GetLocation().GetLineSpan().StartLinePosition.Line - 1;
        expected.Add(id, new
        {
            file,
            line,
            kind = "intent",
            site = $"fn {Site(node)} (line {line})",
            covered_region = "function",
            text_hash = Hash(id),
            body_hash = Hash(injected.Substring(body.SpanStart, body.Span.Length))
        });
    }
    var dest = Path.Combine(output, file);
    Directory.CreateDirectory(Path.GetDirectoryName(dest)!);
    File.WriteAllText(dest, injected);
}
if (expected.Count == 0) throw new InvalidOperationException("No probe targets");
File.WriteAllText(Path.Combine(output, "Decoys.cs"), """
class Decoys {
    const string Text = @"
// @aristo intent(""string"", id = ""not_real"")
";
    /*
    // @aristo intent("block", id = "not_real")
    */
    /// // @aristo intent("doc", id = "not_real")
    void Unclaimed() {}
}
""");
File.WriteAllText(Path.Combine(output, "expected.json"), JsonSerializer.Serialize(expected));
Console.WriteLine($"Injected {expected.Count} directives");
