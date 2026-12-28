# Glossary

The vocabulary Aristo uses, defined once. If a term in the
[manifesto](./MANIFESTO.md), the README, or the CLI isn't clear,
it's here.

## The words behind the name

**Aretê** (ἀρετή) — Classical Greek for excellence as habituated
practice: the virtue of the craftsperson who keeps showing up. The
root idea behind the project — and the name of the top badge tier.

**Aristos** (ἄριστος) — The Greek superlative: the best, the finest.
The source of the product name.

**Aristo** — The open-source SDK: the CLI, the Rust annotation macros,
the index format, and the verification orchestration. MIT-licensed.
Install the CLI with `cargo install aristo-cli`.

**Aretta** — The company behind Aristo. Maintains the SDK and runs the
paid backend for deeper machine-checking and hosted solutions.

## The practice

**Annotation** — A natural-language claim attached to code, often a
function, type or statement. You or your agent writes it; you
exercise judgment about which claims are worth making and accept them
into the codebase. The human-readable artifact — and the one place
your thinking still does the work.

**Directive** — A `// @aristo` line comment that attaches an
annotation to code in C, TypeScript or JavaScript. The CLI reads it;
your program doesn't. No npm package needed. For example, in TypeScript:

```ts
// @aristo intent("Reading the next item leaves it in the queue.", id = "peek_preserves_queue")
export const peek = (queue: string[]) => queue[0];
```

**Intent** — A claim about what the code does. The common case.
Write `#[aristo::intent("…")]` in Rust or `// @aristo intent("…")`
in C, TypeScript or JavaScript.

**Assumption** — A condition the code relies on rather than guarantees.
Write `#[aristo::assume("…")]` or `// @aristo assume("…")`.
Documentation-only by design — assumptions are recorded, never
verified.

**Specification** *(on the roadmap)* — The machine-checkable artifact
derived from an annotation, stored under `.aristo/specs/`. Where an
*annotation* is prose a human reads, a *specification* is what the
stronger verify modes check against. The two are deliberately
distinct.

**The verify spectrum** — How rigorously a claim is checked, set per
annotation:
- `verify = false` — a claim only. Useful documentation; no
  verification.
- `verify = "neural"` — an AI critic reads the function against the
  claim and renders a verdict.
- `verify = "test"` *(in progress)* — the claim is checked against
  your existing tests, augmented with a derived assertion. Builds on
  the specification work above.
- `verify = "full"` *(design partners)* — the **strongest** mode: the
  server does the best check it can, escalating from tests up to full
  formal proofs.

**Staleness** — A proof no longer validates against the current
source. For example, editing a claim's words or its covered body
changes a hash recorded in the proof. *Stale* means re-check the
claim, not that it's false. A claim without a proof is *unknown*.

**The index** — An inventory of annotations, including their ids,
hashes, verification methods and statuses. `.aristo/index.toml` is
a gitignored local cache. `aristo status` can rebuild the inventory
in memory without a prior stamp. The statusline's
**`cached (may be stale)`** label means its counts come from a
snapshot, not a fresh read of source and proofs.

**Audit** — An offline check of proofs against source, not a new
verification. `aristo verify --audit --strict` protects existing
evidence. `aristo verify --audit --require-evidence` also gates
unverified neural claims and missing Git history. See
[choosing a CI policy](./GETTING-STARTED.md#choosing-a-ci-policy).

## Trust signals

**The tiers** — A codebase's verification maturity, summarized as one
grade on a path:
- **Aspirant** — seeking the path; has annotations, minimal
  verification.
- **Apprentice** — learning the practice; lint and critique pass.
- **Adept** — demonstrating skill; meaningful verification coverage.
- **Ascendent** — rising toward areté; near-full verification. The
  free-tier ceiling.
- **Areté** — excellence achieved. Hidden until reached; gated on
  server-bound formal proofs.

**Badge** — The shields.io-style SVG (`aristo badge`) that renders a
project's current tier. The public face of the practice.

**The `aristos:` namespace** — The id prefix marking a server-bound
annotation: one whose verification carries a certificate issued by
Aretta's backend. Reaching the Areté tier requires proofs in this
namespace.
