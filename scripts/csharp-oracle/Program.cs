// Uses the .NET SDK's compiler, not the grammar being checked. Writes to an empty scratch dir only.
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;

static IEnumerable<SyntaxNode> Targets(string source)
{
    var tree = CSharpSyntaxTree.ParseText(source);
    var errors = tree.GetDiagnostics().Where(d => d.Severity == DiagnosticSeverity.Error);
    if (errors.Any()) throw new Exception(string.Join("\n", errors));
    return tree.GetRoot().DescendantNodes().Where(n => n is MethodDeclarationSyntax
        or ConstructorDeclarationSyntax or LocalFunctionStatementSyntax
        or PropertyDeclarationSyntax or BaseTypeDeclarationSyntax);
}
static SyntaxNode Body(SyntaxNode n) => n switch
{
    BaseMethodDeclarationSyntax m => (SyntaxNode)m.Body ?? m.ExpressionBody?.Expression ?? n,
    LocalFunctionStatementSyntax f => (SyntaxNode)f.Body ?? f.ExpressionBody?.Expression ?? n,
    _ => n
};
static string Hash(string bytes) => "sha256:" + Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(bytes))).ToLowerInvariant();
if (args.Length != 2) throw new ArgumentException("Expected: <clean source tree> <new scratch directory>");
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
            kind = node.Kind().ToString(),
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
