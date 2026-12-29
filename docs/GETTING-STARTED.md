# Getting started

Your coding agent can write and check claims as it codes. The claims
live in your source and the proofs travel with it in version control.
This guide follows one claim from its first check through a refactor
that breaks it.

For *why* before *how*, read the [manifesto](./MANIFESTO.md). Terms
are in the [glossary](./GLOSSARY.md).

## How Aristo works with your agent

- **Your agent writes the claims.** As it writes a function, it adds
  a claim above it saying what the function is for. That's an
  attribute in Rust, or a `// @aristo` directive in C, TypeScript
  and JavaScript. (The `aristo-authoring` skill.)
- **Your agent verifies them — and brings the results back.** It
  checks each claim against the code, then surfaces the verdict for
  review. (The `aristo-verify` and `aristo-critique` skills.)
- **The index is derived, not hand-maintained.** `.aristo/index.toml`
  is a local cache, not committed state. You can read current claims
  and proof status without running `aristo stamp`. In CI,
  `aristo verify --audit` checks source and proofs directly.
- **You bring judgment.** You decide which claims are worth making
  and accept them into the codebase. Aristo verifies the claims you
  keep; it doesn't decide them for you.

The CLI underneath is what the skills call. We'll use it here to
see what your agent sees.

## One-time setup

```console
$ cargo install aristo-cli   # the `aristo` CLI
```

**Rust:** also run `cargo add aristo` in your crate for the macros.

**TypeScript / JavaScript (Alpha):** you still install the CLI with
Cargo. Directives are comments, so there's no npm package to install
and nothing to import. Check with `aristo lang --file src/clamp.ts`.
If your release doesn't include the feature you need, run
`cargo install --locked --path crates/aristo-cli` from the root of
an Aristo checkout that does.

You can inspect a project's intents **before running `aristo init`**.
Try `aristo list --json`, then `aristo show <id>` for an id from the list.
Both commands use the nearest `aristo.toml` in the current directory or
its parents. If none exists, they read the current directory as if it
had an empty `aristo.toml`. They don't create a config, index or `.aristo/`
directory. Run them from the project root to include the whole project.

To set up a workspace, run this from **your project's root**:

```console
$ aristo init
```

This creates `aristo.toml` and the `.aristo/` layout and gitignores
the local cache.

In a TypeScript or JavaScript project, check `[index] exclude` in
`aristo.toml`. When `init` detects the project it seeds a **new**
config with globs for `dist/`, `build/`, `out/`, `.next/` and
`coverage/`. With an existing config or a root `Cargo.toml`, add
those globs yourself (e.g. `"**/dist/**"`). Exclude generated copies
or the same claim can get indexed twice. The walker skips
`node_modules/` but doesn't read `.gitignore`.

### Install skills for your agent

For **Claude Code**, run `aristo install-skills --agent claude-code`.
Cursor, Codex, OpenCode and Antigravity are also supported;
`aristo install-skills --list-agents` shows the names to use.

## The loop in practice

Now you work with your agent as usual. With the authoring skill
installed, it writes the claim alongside the code. Pick one of
these examples — ids are unique across a project.

In Rust:

```rust
/// Clamp `value` into the inclusive range `[lo, hi]`.
#[aristo::intent(
    "For lo <= hi, the result is in [lo, hi].",
    verify = "neural",
    id = "clamp_in_range",
)]
pub fn clamp(value: i64, lo: i64, hi: i64) -> i64 {
    value.max(lo).min(hi)
}
```

In TypeScript (`src/clamp.ts`), or in a JavaScript module with the
`: number` type annotations removed:

```ts
// @aristo intent("For finite inputs with lo <= hi, the result is in [lo, hi].",
//   verify = "neural", id = "clamp_in_range")
export function clamp(value: number, lo: number, hi: number) {
    return Math.min(Math.max(value, lo), hi);
}
```

Put the directive on its own line above the function, not in JSDoc.
If the argument list is still open, continue on the very next `//`
line. A blank line before the function breaks the attachment.

`aristo lang` recognizes `tsconfig.json` or a `package.json` with
TS/JS sources. In a mixed repo, ask for the file you're editing:
`aristo lang --file src/clamp.ts`. The walker reads `.ts` (including
`.d.ts`), `.mts`, `.cts`, `.tsx`, `.js`, `.jsx`, `.mjs` and `.cjs`.

Both examples have three parts: the **claim** (what the function is
for, in plain language), the **verify mode** (`neural` — an AI critic
reads the code against the claim), and a stable **id** so the claim
can be tracked as the code evolves.

Look up the claim directly, even if you added it after `init`:

```console
$ aristo show clamp_in_range
```

Look for `fn clamp` and the two hashes — one for the words, the
other for the body. While comment support is in Alpha, choose a
stable id up front and edit the directive in source. Don't rely on
`lint --fix`, `rename` or `canon accept` to rewrite it.

The claim is recorded but not yet verified. Ask your agent to check
`clamp_in_range` with `/aristo-verify`
in Claude Code. Use the explicit `verify = "neural"` shown above:
with a neural project default, `verify = true` can queue a check
whose proof the current validator rejects.

The skill checks each pending claim against its function and produces
a verdict. Given those bounds, the inner operation enforces the lower
limit and the outer one enforces the upper limit. The claim **holds**.
Your agent brings the verdict back for review.

## Drift gets caught

Once the proof is on disk, try a refactor that drops the upper
bound. Leave the original annotation in place:

```rust
pub fn clamp(value: i64, lo: i64, hi: i64) -> i64 {
    value.max(lo)          // upper bound gone — result can exceed hi
}
```

Or, in TypeScript:

```ts
export function clamp(value: number, lo: number, hi: number) {
    return Math.max(value, lo);
}
```

Both compile. A shallow test might still pass. Now run:

```console
$ aristo verify --audit --strict
```

The audit reports `clamp_in_range` as **stale** and exits non-zero.
It catches a changed body; it doesn't decide whether the change
broke the promise. That's what the re-check is for.

Ask your agent to re-check the claim. This time there's a
counterexample:

> Refuted. With value 12 and bounds 0 and 10, the function returns
> 12. The result exceeds the upper bound.

The audit caught the drift. The re-check told you why it mattered.
You fix the function — or the claim — and move on.

## Reviewing the results

Your agent brings the verdicts back to you. Proofs are written to
`.aristo/proofs/`, where you can inspect them before committing them
with the code. Use `aristo show clamp_in_range` to revisit this claim.

The `aristo-critique` skill reviews the prose itself. You can
accept, refuse or defer its suggestions.

## Checking in

Run `aristo status` for current verification rates and your tier,
or `aristo badge` for the README badge. No stamp is needed. When
the local index is missing or out of date, reads regenerate it in
memory without writing it back.

For a script or an agent, `aristo list --json` returns every matching
annotation in id order, with its `text`, `text_hash`, `body_hash`,
`covered_region` and, when known, its one-based `line`. Narrow it with
`--filter`. `aristo show --json <id>` adds details such as child
annotations.

The statusline is different: **`cached (may be stale)`** means its
counts come from the local snapshot. Even a check mark can predate
your edits. To refresh the snapshot without contacting the canon
server, run `aristo stamp --skip-canon`. This can also update
generated documentation.

The first indexed TypeScript or JavaScript annotation, even an
assumption, brings both languages into the coverage calculation.
Unannotated scripts alone don't lower a Rust project's score.
`[index] exclude` applies to both indexing and coverage. Aristo
still reads claims in
`.d.ts`, `*.test.*`, `*.spec.*` and `__tests__/`, but skips those
files and bodiless signatures when counting functions.

## Choosing a CI policy

Commit the source and its `.aristo/proofs/` files together. An audit
checks them without running an agent or contacting a server.

- **Report only:** `aristo verify --audit` shows what is fresh,
  stale, refuted, unverified or orphaned.
- **Protect existing evidence:** `aristo verify --audit --strict`
  fails on stale, refuted or orphan proofs, and on a tracked proof
  deleted while its claim remains. Removing both is informational.
  A never-verified claim is reported but doesn't fail this check.
- **Also require neural evidence:** `aristo verify --audit --require-evidence`
  includes the strict checks and also fails on unverified neural
  claims (including those using the project default) or unavailable
  deletion history. Unverified `test` claims await a runner and don't
  fail. An inconclusive verdict is reported as unverified, and
  neither policy fails on it yet.

`aristo init --ci` writes a starter workflow to
`.github/workflows/aristo.yml`. Its checkout step sets
**`fetch-depth: 0`** so Git can compare tracked proofs at HEAD and the
pull request or push base. Locally the comparison uses HEAD and its
first parent. Without that history, `--strict` warns and skips the
deletion check; `--require-evidence` fails.

```yaml
- uses: actions/checkout@v4
  with:
    fetch-depth: 0
```

The starter uses the action's strict audit. To opt into the stronger
policy, run the evidence command above with a CLI that supports it.
Check `aristo verify --help` on the runner, not just on your machine.

The starter also checks lint and generated docs. With the default
`[doc] commit_artifacts = true`, run `aristo doc` after editing claims
and commit the changes under `.aristo/doc/`. The local pre-commit hook
(`aristo init --hook`) is deprecated.

## Where to next

- **[Manifesto](./MANIFESTO.md)** — why verifiable intent, and why now.
- **[Glossary](./GLOSSARY.md)** — the vocabulary, defined once.
- **The `aristo-authoring` skill** — how your agent learns to write
  good claims, and how you shape that taste over time.
- **[Discussions](https://github.com/aretta-ai/aristo/discussions)** — questions, ideas, what we build next. Open.
