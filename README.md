# Aristo

![aristo verified](./docs/badge.svg)
[![CI](https://github.com/aretta-ai/aristo/actions/workflows/ci.yml/badge.svg)](https://github.com/aretta-ai/aristo/actions/workflows/ci.yml)
[![crate](https://img.shields.io/crates/v/aristo.svg)](https://crates.io/crates/aristo)
[![docs](https://docs.rs/aristo/badge.svg)](https://docs.rs/aristo)
[![license](https://img.shields.io/crates/l/aristo.svg)](./LICENSE)

> **Alpha — actively seeking feedback.** Aristo is in active
> development. The code is open under MIT and stays that way.
> Day-to-day work goes to paid pilots and design partners;
> [Discussions](https://github.com/aretta-ai/aristo/discussions) are
> wide-open and feedback is what we want from you right now. Issues
> and PRs welcome.

**Verifiable intent, inline with code.** Write a claim above a function
in Rust, C, C++, C#, Python, Go, TypeScript or JavaScript saying what it's supposed to do.
Aristo hashes the function body and the claim separately. If either hash
changes after verification, the old proof goes stale. You choose
how each claim gets verified based on what it's worth.

Built for agent-edited codebases. Intent that used to live in the
implicit channels — author memory, code review, "the team just
knows" — has to become a first-class artifact now.
[Read the manifesto →](./docs/MANIFESTO.md)

<!-- TODO: walkthrough GIF (~60s: init → annotate → verify → drift caught → badge). See memory: aristo-readme-gif-todo. -->

> **Working on infrastructure code in Rust?** Databases, smart
> contracts, compilers, runtimes — or facing this kind of pain
> somewhere else in your codebase. If Aristo could help your team,
> [book a quick call](https://calendly.com/sushant-aretta/30min). No sales, no pressure — we want to
> understand your problem so we can make Aristo better.

## How it works

Aristo is agent-native. Your coding agent writes and verifies intent
as it codes, using Aristo's skills. You decide which claims are worth
making and review the verdicts your agent brings back. The CLI
underneath is what the skills call.

The full loop — set up, write a claim, verify it, watch drift get
caught — is in **[Getting started](./docs/GETTING-STARTED.md)**.

## Install

```bash
cargo install aristo-cli  # the `aristo` CLI
```

**Rust:** also run `cargo add aristo` in your crate for the macros.

**TypeScript / JavaScript (Alpha):** directives are comments — no
npm package or import. Check for TypeScript with
`aristo lang --file src/clamp.ts`. If your release predates the
features you need, run `cargo install --locked --path crates/aristo-cli`
from the root of an Aristo checkout containing them.

**[C# (Alpha)](./docs/csharp.md):** put directives in `//` comments
above a method or type. The CLI doesn't need a .NET SDK or NuGet package.

**[Python (Alpha)](./docs/comment-claims.md#python):** use `# @aristo` comments
above functions and classes, before any decorators.

**[Go (Alpha)](./docs/comment-claims.md#go):** use `// @aristo` comments
above functions and methods. Use `Receiver.Method` to target a method by name.

**[C](./docs/comment-claims.md#c) and [C++](./docs/comment-claims.md#c-methods-and-templates):** use `// @aristo` or
`/* @aristo ... */` before the definition. The CLI doesn't expand macros.

In your project root, run `aristo init`, then pick your agent:

- **Claude Code:** `aristo install-skills --agent claude-code`.
  Cursor, Codex, OpenCode and Antigravity are also supported.

**Updating.** `aristo` checks crates.io at most once a day and prints a
one-line notice when a newer release is out. To update a crates.io
installation, run `cargo install aristo-cli --locked --force` or use
[cargo-update](https://github.com/nabijaczleweli/cargo-update).
Nothing self-updates — the version stays pinned until you choose. The
check is silent in CI and when output is piped; set
`ARISTO_NO_UPDATE_NOTIFIER=1` to turn it off entirely.

After upgrading the CLI, re-pin your installed agent skills so they match
the new version: `aristo install-skills --check` reports any that are
stale, and `aristo install-skills --update` re-pins them in place.
`aristo status` and the post-command notice flag stale skills too. On
Claude Code, `install-skills` also adds a SessionStart hook that flags
stale skills as each session opens, so your agent can offer to refresh
them — it never rewrites anything on its own.

## What a claim looks like

In Rust, use an attribute:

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

Here's the same claim as a TypeScript `// @aristo` directive.
For a JavaScript module, drop the `: number` annotations.

```ts
// @aristo intent("For finite inputs with lo <= hi, the result is in [lo, hi].",
//   verify = "neural", id = "clamp_in_range")
export function clamp(value: number, lo: number, hi: number) {
    return Math.min(Math.max(value, lo), hi);
}
```

Keep the directive next to the function, with no blank line between.
Choose one example per project — ids are shared across languages.
Run `aristo show clamp_in_range` to check the attachment.

## Checking for drift

`aristo status` reads current source and proofs. No stamp is needed.
The statusline's **`cached (may be stale)`** counts describe a local
snapshot, not a check of your latest edits.

After verification, drop the upper bound in either example and run
`aristo verify --audit --strict`. It reports a **stale** proof and
exits non-zero. It also fails on refuted or orphan proofs and tracked
proofs deleted while the claim remains. A never-verified claim is
reported, not a failure.

Use `aristo verify --audit --require-evidence` to also fail on
unverified neural claims or unavailable Git history. Set
`fetch-depth: 0` on the CI checkout step for deletion checks;
without history, strict audit alone warns and skips that check.
[Choosing a CI policy](./docs/GETTING-STARTED.md#choosing-a-ci-policy)
explains the difference.

## Status

**Alpha.** The offline core is usable today and open under MIT.

- **Free, now:** writing claims, neural verification, lint, critique,
  `doc`, `graph`, the badge, and the full local index.
- **Design partners:** `verify = "full"` — the strongest checking,
  from tests up to formal proofs, via Aretta's backend.
- **In progress:** `verify = "test"` and the derived specifications it
  builds on.

Tiers climb Aspirant → Apprentice → Adept → Ascendent → Areté as a
codebase's verification deepens.

## Documentation

- **[Manifesto](./docs/MANIFESTO.md)** — why verifiable intent, and why now.
- **[Getting started](./docs/GETTING-STARTED.md)** — the agent-first walkthrough.
- **[Glossary](./docs/GLOSSARY.md)** — the vocabulary, defined once.
- **API docs** — [`aristo`](https://docs.rs/aristo) · [`aristo-core`](https://docs.rs/aristo-core) · [`aristo-macros`](https://docs.rs/aristo-macros) · [`aristo-cli`](https://docs.rs/aristo-cli)
- **CLI reference** — add `--help` to a command, e.g. `aristo verify --help`.
- **[Changelog](./CHANGELOG.md)** — per-commit release notes.

## Workspace layout

```
crates/
├── aristo/         meta-crate Rust users add via `cargo add aristo`
├── aristo-core/    shared library: types, index format, verification, source extraction
├── aristo-macros/  proc-macros (#[aristo::intent], #[aristo::assume]) — intentionally thin
└── aristo-cli/     binary crate (the `aristo` CLI)
```

This repo is the canonical Rust implementation. The CLI reads Rust,
C, C++, C#, Python, Go, TypeScript and JavaScript directly. Other-language SDKs (Python,
Go, …) will shell out to this CLI, so there's one source of truth.

## Contributing

Aristo is small, focused, and moving fast — help is welcome.

- **Questions, ideas, feedback** → [Discussions](https://github.com/aretta-ai/aristo/discussions).
- **Bugs, feature requests** → [Issues](https://github.com/aretta-ai/aristo/issues).
- **Working agreement** → [`CLAUDE.md`](./CLAUDE.md): conventional commits, small-batch ship discipline, "specifications are the truth," a CHANGELOG bullet per commit, and the pre-commit hook.

CI runs the `aristo` annotation pipeline (`verify --audit` for a proof
freshness report, `lint --check`, `doc --check`) and standard Rust
checks (`fmt`, `clippy`, `test`, release build, `cargo doc`, MSRV 1.88).

## License

MIT — see [`LICENSE`](./LICENSE). And it stays MIT.
