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
For Pi, look for `pi` in `aristo install-skills --list-agents`. If
your release doesn't include the feature you need, run
`cargo install --locked --path crates/aristo-cli` from the root of
an Aristo checkout that does.

From **your project's root**, run:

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

For **Pi** (project-only), run:

```console
$ aristo install-skills --agent pi
```

Review the skills in `.pi/skills/` and the advisory extension
`.pi/extensions/aristo.ts` before loading them. Extensions run as
you. In a trusted Pi project, use `/reload`, then `/skill:aristo-help`.
The extension can show reminders and cached status. It doesn't
verify claims for you. Set `ARISTO_PI_DISABLE=1` to disable its hooks.
Shipyard desktop needs a host change to load this integration.

For **Claude Code**, use `aristo install-skills --agent claude-code`
instead. Cursor, Codex, OpenCode and Antigravity are also supported;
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
`clamp_in_range` with `/skill:aristo-verify` in Pi or `/aristo-verify`
in Claude Code. Use the explicit `verify = "neural"` shown above:
with a neural project default, `verify = true` can queue a check
whose proof the current validator rejects.

The skill checks each pending claim against its function and produces
a verdict. Given those bounds, the inner operation enforces the lower
limit and the outer one enforces the upper limit. The claim **holds**.
Your agent brings the verdict back for review.

## Drift gets caught

Here's the part that earns Aristo its place.

Later — another session, maybe another agent — a refactor quietly
drops the upper bound:

```rust
pub fn clamp(value: i64, lo: i64, hi: i64) -> i64 {
    value.max(lo)          // upper bound gone — result can exceed hi
}
```

It compiles. A shallow test might still pass. But the function no
longer does what its claim says. The next commit's stamp catches it:

```console
  new: 0, unchanged: 0, body-drifted: 1, text-changed: 0, removed: 0
  • clamp_in_range: body changed — status was Verified, now Stale
```

The verification no longer applies to this code, so the claim is
flagged **stale** — loudly, before it ships. Your agent re-runs
`/aristo-verify` on the stale entry. This time the critic
reads the new body against "returns a value within [lo, hi]" and
finds it false:

> Refuted. The function returns `value.max(lo)`, which has no upper
> bound; for `value > hi` the result exceeds `hi`, violating the
> claim.

The drift didn't slip through. The claim that stopped holding got
flagged the moment the code changed, the re-check said exactly why,
and your agent brought the refutation back to you. You fix the
function — or the claim — and move on.

## Nothing lands unreviewed

Your agent doesn't quietly write its conclusions into your code — it
brings them back to you. When it finishes verifying, it surfaces each
verdict in the conversation and asks you to **accept or refuse**. You
rule on each one right there. Only what you accept gets written to
`.aristo/proofs/` and committed; the rest is dropped.

Critique runs the same handoff. The `aristo-critique` skill raises
findings on your annotation prose and presents each for the same
accept / refuse / defer call — and a finding stays open, re-surfacing
until you've ruled on it. Nothing closes on its own.

This is the workflow, not an extra step bolted on. The agent does the
labor — drafting claims, checking them, flagging weak prose — and
hands every result back for your judgment. What ends up in your repo
is a record of what you accepted, not another layer of unreviewed AI
output bloating your codebase.

## Checking in

When you want to see where a codebase stands:

```console
$ aristo status
...
Tier:
  Score:             0.050  (visible)
  Tier:              Aspirant
```

- `aristo status` — verification rate per mode, and your current tier.
- `aristo badge` — the README badge (Aspirant → Apprentice → Adept →
  Ascendent → Areté).
- `aristo show <id>` — the full record for one annotation.

These are for looking, not for driving. The everyday work stays in
your agent.

## Supported agents & integrations

Skills install into **Claude Code**, **Cursor**, **Codex**,
**OpenCode**, and **Antigravity** (`aristo install-skills --agent
<name>`). Alongside them, `aristo init --ci` writes a **starter CI
workflow** (`.github/workflows/aristo.yml`) you can build on. A local
pre-commit hook is available via `aristo init --hook`, but it is
deprecated: CI (`aristo verify --audit`) is the enforcement point.

## Where to next

- **[Manifesto](./MANIFESTO.md)** — why verifiable intent, and why now.
- **[Glossary](./GLOSSARY.md)** — the vocabulary, defined once.
- **The `aristo-authoring` skill** — how your agent learns to write
  good claims, and how you shape that taste over time.
- **[Discussions](#)** — questions, ideas, what we build next. Open.
