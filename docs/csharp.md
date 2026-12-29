# C# source claims (alpha)

Use the Aristo CLI. No attribute class, NuGet package, compiler plug-in or
.NET SDK is needed to extract claims. The CLI parses source, not a solution build.

```csharp
namespace Billing;

partial class Invoice
{
    // @aristo intent("The outstanding balance cannot be negative.",
    //   verify = "neural", id = "balance_nonnegative")
    public decimal Balance(decimal total, decimal paid) => Math.Max(0m, total - paid);
}
```

In the project root:

```sh
aristo init
aristo lang --file Invoice.cs
aristo stamp --skip-canon
aristo show balance_nonnegative
aristo verify --audit
```

Audit reads existing proofs; it doesn't run a critic or your .NET tests. **Unverified is not
verified**, even if audit exits successfully. Use `--audit --require-evidence` to fail on
missing neural evidence. Once a proof exists, changing the expression above makes it stale.

## What a directive covers

- Write a standalone `// @aristo intent(...)` or `// @aristo assume(...)` immediately before
  the target, above any attributes. Stack directives or continue an open argument list on
  the next `//` line. A blank line detaches. Block comments, XML doc text and strings are not
  directives. The same arguments work as in TypeScript, including `parent`; don't put
  `verify` on an assumption.
- By default the next declaration or in-method statement is the target. To select by name
  within this file, use `site = "Billing.Invoice.Balance(decimal,decimal)"` as the **first**
  argument. Omit the signature only if unique. Constructors use `<init>`. The selector is
  syntactic, not a compiler identity: it doesn't resolve aliases. Include `ref`, `in` or
  `out` before the parameter type when selecting by signature, e.g. `C.Read(ref int)`.
  Include those modes on enclosing methods when selecting a local function, too.
  Verbatim identifiers name the same symbol as ordinary identifiers (`@Box` and `Box`),
  but `@int` names a user type, not the built-in `int`. Unicode formatting characters
  don't distinguish identifiers. Generic arity and explicit interfaces distinguish
  overloads even when their displayed sites coincide. Use adjacency for these.
  Ambiguity, malformed arguments, unsupported targets and errors in the target
  are diagnostic.

- Methods, constructors and local functions cover their block including braces, or the
  expression without the arrow or terminal semicolon. The signature and constructor
  initializer aren't in a block hash. A bodiless method covers the declaration itself.
  A statement covers just that statement. LINQ and lambdas stay in the enclosing bytes.
  A property (including accessors and initializer), class, struct, interface, enum or record
  covers the whole declaration, including its attributes. Partial declarations are
  independent. No synthetic members or separate accessor targets.
- Body bytes are verbatim, including line endings. Claim text is whitespace-normalized.
  An omitted id uses Aristo's common deterministic rule (kind, text, site, collision
  ordinal), not line number or body. Give claims explicit, unique ids to survive moves,
  signature changes and renames. Edit comment directives by hand, not with Rust rewrites.

## Project scope and limits

The walker and freshness check read case-sensitive `.cs` files in every project.
`lang` and new-project defaults recognize a root .csproj, .sln, .slnx or .cs after Rust
and TypeScript signals. New C# configs exclude `**/bin/**` and `**/obj/**`; add them to
existing configs yourself. Exclude generated files and test projects explicitly as needed.
An indexed C# annotation opts the project into counting C# implementations (methods,
constructors, local functions), independently of TypeScript. Properties and signatures
aren't counted as functions.

The parser uses tree-sitter-c-sharp 0.23.1 (ABI 14). It doesn't evaluate preprocessor
symbols, follow project references, run generators or retry with Roslyn. Don't rely on
conditional compilation to hide claims. No C# instrumentation or verification runner
ships with this front-end. See the [fixture](../crates/aristo-core/tests/fixtures/csharp/targets.cs)
and [drift test](../crates/aristo-cli/tests/comment_frontends.rs).

## Compiler comparison

[Run the Roslyn oracle](../scripts/source-oracle/README.md) without building
the target project. For Newtonsoft.Json 13.0.3, Roslyn's .NET 6 branch
selection produced 2,378 method, constructor and local-function probes.
All matched the directive line, qualified name, region and both hashes; no extra claims.

This is a configuration-specific result, **not** evidence that the walker
evaluates conditional compilation. In the unprocessed checkout, with no
Roslyn symbols set, 1,059 of 1,898 probes matched. The other 839 were in
27 files rejected for syntax errors. Each file was checked separately;
an ordinary project walk stops on the first such diagnostic.
