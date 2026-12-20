# ADR: TypeScript / JavaScript front-end

**Status:** Implemented (Alpha), contract v1.1. See the [slice plan](../ROADMAP.md#typescript--javascript-front-end).
**Driver:** Run the author → verify → change → audit loop on a snapshot of Shipyard, including TSX and plain JavaScript, without changing how the application builds.

## Context

A claim on a component, an async handler or a store method should go stale when its implementation changes. Before this change, Aristo could track the Rust half of a feature but not the TypeScript driving it. Shipyard gives us real source, generated output and test files against which to check attachment, false positives, drift and the cost of a walk.

Three precedents matter:

- C already uses tree-sitter to attach `// @aristo` comments to source (`crates/aristo-core/src/walk/extract_c.rs`). The rest of the pipeline sees the same annotations as it gets from Rust macros.
- Harsh Deshpande's [Rust/C compatibility corpus (#107)](https://github.com/aretta-ai/aristo/pull/107) and [language registry (#124)](https://github.com/aretta-ai/aristo/pull/124) are a separate stack, not a dependency of this change. Keep one TS/JS provider with an extension-to-dialect mapping. When the registry lands, that's one row, not eight providers or a second registry.
- `aretta-code/packages/server/src/specgraph/anchor.ts` uses `web-tree-sitter` to anchor ranges in `.ts` and `.rs`. It canonicalizes syntax and hashes signatures separately. Reuse the idea of selecting a syntax node, **not** those hash semantics: Aristo already has a proof format and a drift rule.

The [archived roadmap (K3)](https://github.com/aretta-ai/aristo/blob/3ed1c903498717e412534172f5fd509c04f65260/docs/ROADMAP.md#L163) envisaged a sibling `aristo-typescript` SDK. The [README](../../README.md) says other SDKs shell out to this CLI. A language front-end and an SDK are different decisions: implement the former here and leave any future wrapper a single CLI to call.

## Decision

Use `tree-sitter-typescript` 0.23 as the primary parser in `aristo-core`, with a validated Oxc fallback for grammar gaps. No Node process, compiler plug-in, import or runtime dependency in the consumer. The source walk and freshness check share `language_for_extension` in `walk/fs.rs`. Extensions are case-sensitive:

| Extensions | Grammar |
|---|---|
| `.ts` (including `.d.ts`), `.mts`, `.cts` | TypeScript |
| `.tsx`, `.js`, `.jsx`, `.mjs`, `.cjs` | TSX, so JavaScript can contain JSX |

### Parser selection

A syntax error elsewhere in a file shouldn't hide a claim on an intact function. Tree-sitter can recover locally, but it also flags some valid constructs, including import types and variance annotations. On its own it matched 216,446 of 240,442 injected directives in the parser comparison. The rejected files matter: one extraction error can stop a project walk.

If tree-sitter rejects a target that overlaps a syntax error, retry the **original file** with Oxc. Accept only a diagnostic-free parse that accounts for the triggering directive. Rebuild the entire result from that parse, including comments and byte ranges; never splice results from the two trees. Bound nesting before invoking the recursive fallback. Malformed directives and failed name lookups do not trigger the fallback.

With that fallback the independent TypeScript compiler oracle found **240,442/240,442** exact matches (attachment, body and text hashes) across nine source corpora, with no decoy matches or crashes. That's a corpus result, not a guarantee for every dialect. Pin Oxc to the 0.96 series for the workspace's Rust 1.88 MSRV. The fallback adds 38 crates and no additional C code.

**Parity guard:** [`extract_ts/parity.rs`](../../crates/aristo-core/src/walk/extract_ts/parity.rs) forces the primary path with retries disabled and calls the fallback independently. Where both succeed, compare the annotations **and the actual body slices**. Run golden fixtures with LF and CRLF and check diagnostic line numbers when both paths reject a directive. For a grammar gap, check the public extractor against the clean fallback. For the intentionally broken recovery fixture, also compare both paths on the intact declaration in isolation.

### Directives and attachment

```ts
// @aristo assume("The server supplies a finite, non-negative delay in seconds.")
// @aristo intent("The requested retry delay never exceeds thirty seconds.",
//   verify = "neural", id = "retry_delay_capped")
export const retryDelay = (seconds: number) => Math.min(seconds, 30);
```

Use C's argument grammar (`CArgs`): optional `site = "name"` **first**, then quoted text and optional named arguments. `id` names the claim; `parent` links it to another id or a list of ids. Set `verify` on an `intent`, never on an `assume`. An `assume` records a condition the code relies on, not a proof obligation.

- Recognize actual `//` comments only. Text in `/* … */`, JSDoc, strings, template literals, regular expressions or JSX text is not a directive.
- If the argument list is still open, keep taking immediately following `//` lines until the parentheses balance. Strip the slashes and leading whitespace from each continuation and join with one space. This extends C's single-line form.
- Consecutive directives stack on one target. Look for the declaration or statement starting on the next line, skipping comments and decorators. A blank line breaks attachment. A leading `site = "retryDelay"` overrides adjacency and selects by name anywhere in the same file. For a member use the qualified name (`site = "Store.read"`), not the display prefix (`fn`). File and module declarations take precedence over nested locals. Distinct targets at the same priority are ambiguous: report the directive line rather than picking one. Use adjacency to disambiguate.
- Report malformed or unterminated arguments, detached directives and missing targets as `TsParse` errors naming the **one-based line of the directive**, not the last continuation. Unlike C, do not silently lose a claim.

### Targets

The site is a display label, not an id. Look up a site with `aristo show 'fn Store.read'` or `aristo show fn Store.read`. To select a directive by line, use `aristo show src/store.ts:12`. The region is the existing `CoveredRegion` variant; the final column is the input to the body hash. A block includes its braces.

| Target | Site | Region | Body |
|---|---|---|---|
| Function, async function or generator, including `export`, `export default` and `declare` | `fn NAME`; `fn default` if anonymous default | `Function` | Block; whole declaration if bodiless |
| `const` / `let` / `var` bound to an arrow or function expression, including exports | `fn NAME` | `Function` | Block or expression |
| Class, including abstract, exported or decorated | `class NAME` | `Type` | Class body |
| Method, constructor, getter, setter, static, `#private` or abstract member; arrow/function-valued property | `fn CLASS.MEMBER` | `Function` | Block or expression; member text if bodiless |
| Other class property | `field CLASS.MEMBER` | `Field` | Member text |
| Interface | `interface NAME` | `Type` | Interface body |
| Type alias | `type NAME` | `Type` | Aliased type |
| Enum or `const enum` | `enum NAME` | `Type` | Enum body |
| Enum member | `field ENUM.MEMBER` | `Field` | Member text |
| Namespace, module or `declare module "x"` with a body | `mod NAME` | `ModuleInlineBody` | Block |
| Other `const` / `let` / `var` | `const NAME` | `Statement` | Declaration statement |
| Method or arrow-valued property of `const NAME = { … }` | `fn NAME.KEY` | `Function` | Block or expression |
| Statement inside a function, method or arrow block | Enclosing function's site | `Statement` | Next statement in that block |
| Export list, bodiless ambient module or other top-level statement | `stmt` | `Statement` | Whole statement |

An export list such as `export { a as b };` is a single statement. Neither an individual specifier nor its alias is a target; `site = "b"` doesn't resolve through the export. For a multi-binding declaration, adjacency picks the first binding; use `site` for another.

Inside a function block the statement rule takes precedence, even for local declarations. Overload signatures immediately followed by their implementation are **one target**. Hash the implementation block, not a signature. Without an implementation (including in `.d.ts`), the declaration itself is the evidence available.

### Hashes and failure boundary

Pass the selected source slice to `make_annotation`. The text hash trims and collapses whitespace in the claim. The body hash uses verbatim source bytes through the last code token, preserving CRLF. Exclude the trailing `;` delimiter from class and interface member ranges. The attaching directive, intervening comments and a trailing `//` comment after the last token (including a closing brace) are outside the range. Whitespace and comments **between** tokens inside the range still count. Changing a parameter type outside a function block alone won't invalidate its body hash. A statement claim narrows that boundary further.

Without the substring `@aristo`, extraction returns an empty list without parsing. Otherwise emit annotations in source order, even for explicit targets. Tolerate unrelated tree-sitter `ERROR` / `MISSING` nodes. If an error encloses or overlaps the target, require a clean parse or report `TsParse` at the directive. For decorators, a clean reparse without the decorators must preserve the site, region and exact body range. Never hash a guessed boundary. No input should panic the walker.

### Coverage and CLI

- Include TS/JS function counts in coverage and tier only if the project has at least one indexed TS/JS annotation. Even an assumption or documentation-only intent opts in **the whole family** without earning verification credit. Merely having JavaScript in a Rust or C project must not change its score.
- Use the same `[index] exclude` globs for extraction, freshness and function counts. `status`, `metrics`, `badge` and the nudge baseline all use those counts. The walker does not consult `.gitignore`.
- Count implementations: functions with bodies, methods, constructors, accessors, named arrow/function bindings and callable class or object properties. Don't count anonymous callbacks. Skip bodiless signatures, `.d.ts`, `*.test.*`, `*.spec.*` and `__tests__/` for counting. The walker still extracts annotations from those files.
- `aristo lang` checks for `Cargo.toml` first, then `tsconfig.json` or `package.json` with TS/JS sources, then C project signals. In a mixed checkout, `aristo lang --file src/view.tsx` selects by extension. Detection chooses help text, not which languages the walker reads.
- `aristo init` recommends `cargo add aristo` only for a Cargo project missing the dependency. When TS/JS wins detection and the config is new, it reports and seeds `[index] exclude` in `aristo.toml` with `**/dist/**`, `**/build/**`, `**/out/**`, `**/.next/**` and `**/coverage/**`. The built-in skips remain `.git`, `.aristo`, `target` and `node_modules`. With an existing config or a root `Cargo.toml`, add build excludes explicitly.

### Pi integration

From the project root, `aristo install-skills --agent pi` installs project-only skills under `.pi/skills/` and an advisory extension at `.pi/extensions/aristo.ts`. It doesn't grant trust or change global settings. Review the extension before loading it: it runs as the user. In a trusted Pi project it can surface skill updates, review reminders, nudges and the cached statusline. It neither verifies claims nor enforces CI policy. Set `ARISTO_PI_DISABLE=1` to disable its hooks.

The installer and walker share the reserved extension path. Even in nested packages, source walks, freshness checks and coverage skip that file. Neighboring extensions remain ordinary source. Installing files alone does not enable Shipyard desktop integration. Its host must explicitly support trusted project resources and forward status updates.

## Alternatives considered

- **`tree-sitter-typescript-next` fork.** 240,130/240,442 exact (99.87%). It exports the same native symbols as upstream, so a downstream binary linking both can silently select the wrong grammar. It also depends on a single maintainer.
- **Oxc alone.** A fatal error can lose unrelated claims on valid declarations in the same file, as in the recovery fixture.
- **Tolerate errors inside targets.** Not pursued once the validated fallback matched the corpus. A plausible range from error recovery is not enough to anchor a proof.
- **JSDoc `@aristo` tags.** Familiar for public APIs, but require a second grammar for multiline tags and don't naturally describe individual statements. A separate directive can sit above existing JSDoc without changing it.
- **Decorators.** They need language/toolchain support, can affect runtime behavior and don't cover free functions, type aliases or statements.
- **A TS-native npm SDK.** It would duplicate extraction, index and proof semantics or still need the CLI. Comments need no SDK at all.
- **`ts-morph` or the TypeScript compiler.** Valuable for type resolution, but attachment needs syntax and byte offsets, not a project graph or a JavaScript runtime. Tree-sitter also works on incomplete files.
- **Honor `.gitignore` automatically.** Convenient for build output, but local ignore rules and checkout context could change coverage. Explicit, editable excludes keep the walk reproducible without changing existing Rust/C projects.

## Consequences

A mixed project has one id space, one index and one CI audit. Exclude emitted copies of annotated source or the same id can appear twice. This is a syntax front-end, not a type checker; a fresh body hash isn't evidence that callers or imported types still satisfy an assumption.

Choose stable ids up front and edit directives in source. Automatic comment rewrites for C and TS/JS aren't part of this front-end. In particular, don't depend on `lint --fix` or `rename` to edit these claims. `canon accept` is a separate database workflow.

TS developers still need Cargo to install `aristo-cli`. A thin npm launcher selecting a version-matched prebuilt binary per platform would remove that hurdle without forking the verification logic. That's a proposal, not a package available today.

## Follow-ups

None of these blocks this change. Each records today's behaviour and the next step.

- **CI policy:** `aristo verify --audit --strict` keeps v0.8.4 behaviour and adds the [proof deletion check](./index-as-local-cache.md#4-wiring), which needs full history in CI. `--require-evidence` stays opt-in until existing projects have a path to cover unverified neural claims.
- **Rewrites:** `rename` and `lint --fix` don't edit C or TS/JS comment directives. Edit those claims in source.
- **Distribution:** Installing needs Cargo. The proposed next step is a thin npm launcher that picks a version-matched prebuilt binary per platform and follows the Cargo release.
- **Default method:** Write `verify = "neural"` explicitly until [PR #122](https://github.com/aretta-ai/aristo/pull/122) aligns dispatch and proof validation. With a neural project default, `verify = true` dispatches a neural check that the validator then rejects for a boolean entry.
- **Registry:** When the source-language registry ([PR #124](https://github.com/aretta-ai/aristo/pull/124)) lands, TypeScript/JavaScript becomes one row: dialect selection and the coverage opt-in move there, and the golden cases join its compatibility corpus.

## Appendix: `aristo lang` — TypeScript / JavaScript

The full sheet after the detection line (`aristo lang --file src/view.tsx`). Verify levels describe accepted syntax, not a promise that every backend can check TS/JS. For local verification use `"neural"`.

```text
# Aristo annotation syntax — TypeScript

## Directive form (a `//` line comment directly above the item)
  // @aristo intent("A minute is 60 seconds.", verify = "neural", id = "minute_s", parent = "hour_s")
  export function minute() { return 60; }

## Continuation (keep writing `//` lines until the closing parenthesis)
  // @aristo intent("An hour is 3600 seconds.",
  //   verify = "neural", id = "hour_s")
  const hour = () => 60 * minute();

## Assume (no verify field; states external invariants you rely on)
  // @aristo assume("The system clock is accurate.")
  function nowMs() { return Date.now(); }

## Explicit target (site = "name" as the FIRST argument)
  // @aristo intent(site = "nowSeconds", "Rounds down to whole seconds.", verify = "neural")

  function nowSeconds() { return Math.floor(Date.now() / 1000); }
Use the name alone or a qualified member name such as "Store.read", without "fn".
File and module declarations take priority over locals. Ambiguous names are errors.

## Targets (TypeScript and JavaScript)
  function, arrow or function-valued binding  fn NAME
  anonymous default function export          fn default
  method, accessor, constructor              fn CLASS.MEMBER
  field set to an arrow or function          fn CLASS.MEMBER
  const object method or arrow property      fn NAME.KEY
  class, interface, type alias, enum          class / interface / type / enum NAME
  other class field, enum member             field NAME.MEMBER
  namespace or module with a body            mod NAME
  other const, let or var                    const NAME
  statement inside a function                enclosing function site
  other top-level statement or export list   stmt

## Parent linkage (singular or list)
  parent = "balance_no_duplicate_cells"
  parent = ["a", "b"]

## Verify levels
  false      | documentation only; no check ever runs
  "neural"   | AI-reasoned property check
  "test"     | test-based verification (not yet implemented)
  "full"     | server formal proof attempt (canon-bound claims only)
  true       | resolves to project default in aristo.toml [verify] default_method

## Notes
  No runtime package needed: directives are comments.
  Use standalone `//` lines, not block comments or JSDoc.
  Comments and decorators can intervene. A blank line breaks attachment
  unless `site` names a target elsewhere in the same file.
```
