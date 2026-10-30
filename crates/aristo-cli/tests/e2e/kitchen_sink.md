# The kitchen-sink project, end to end

One small project that uses everything Aristo offers: a ledger with a Rust core and a C storage layer.
Below are the commands a user runs on it, in order, and exactly what they see. A pull request that
changes what a user sees changes this file, and that difference is its effect.

What the project in `kitchen_sink.in/` holds:

| Where | What |
|---|---|
| `src/ledger.rs` | a claim with a proof; a child claim that leaves `verify` to the project default (`neural`) and has a neural proof; an assume; a claim switched to `verify = false` that kept its proof |
| `src/report.rs` | a claim whose proof was made when the file had LF line endings; the file now has CRLF |
| `src/posting.rs` | a statement claim whose proof was made before its statement changed (the fee was 1 and is now 2); a statement marker with nothing after it; a claim whose `parent` names no claim |
| `src/accounts/` | the same claim on the same function in two files, neither with an `id`; only the one in `checking.rs` was verified |
| `src/audit.rs` | an id that `storage/store.c` uses too; one claim written twice in one function, with no `id` |
| `storage/` | C claims; the one in `store.h` sits inside an include guard |
| `docs/design.md`, `tools/check.py`, `legacy/OLD.RS` | text that looks like a claim, in files Aristo does not read |
| `.aristo/nudge-state.toml` | three source edits since a claim was last written |

Each function does what its claim says, so the project can be read as an example of using Aristo.
The proofs are written by hand: no command here checks a claim against its code.

The commands run on a copy of the project. `kitchen_sink.out/` holds `src/ledger.rs` as it must be
at the end: exactly as it went in, since no command here edits source.

## Index the project

```console
$ aristo stamp
? 2
→ Walking source from [..] …
→ Found 15 annotations
error: ambiguous annotation id `aret_v2d6499c6331e68a41b0b7abe47348aeeb` at src/audit.rs:8 and src/audit.rs:10; assign unique explicit IDs

```

## Every claim and its status

```console
$ aristo list
? 2
error: ambiguous annotation id `aret_v2d6499c6331e68a41b0b7abe47348aeeb` at src/audit.rs:8 and src/audit.rs:10; assign unique explicit IDs

```

## One claim in full

```console
$ aristo show ledger_balances
? 2
error: ambiguous annotation id `aret_v2d6499c6331e68a41b0b7abe47348aeeb` at src/audit.rs:8 and src/audit.rs:10; assign unique explicit IDs

```

## The project at a glance

```console
$ aristo status
? 2
error: ambiguous annotation id `aret_v2d6499c6331e68a41b0b7abe47348aeeb` at src/audit.rs:8 and src/audit.rs:10; assign unique explicit IDs

```

## Check the wording and the links

```console
$ aristo lint --check
? 2
error: ambiguous annotation id `aret_v2d6499c6331e68a41b0b7abe47348aeeb` at src/audit.rs:8 and src/audit.rs:10; assign unique explicit IDs

```

## Apply the proofs on disk

```console
$ aristo verify --apply-verdicts
? 2
error: ambiguous annotation id `aret_v2d6499c6331e68a41b0b7abe47348aeeb` at src/audit.rs:8 and src/audit.rs:10; assign unique explicit IDs

```

## Ask for what is still unverified

```console
$ aristo verify
? 2
error: ambiguous annotation id `aret_v2d6499c6331e68a41b0b7abe47348aeeb` at src/audit.rs:8 and src/audit.rs:10; assign unique explicit IDs

```

## Render the claim pages

```console
$ aristo doc
? 2
error: ambiguous annotation id `aret_v2d6499c6331e68a41b0b7abe47348aeeb` at src/audit.rs:8 and src/audit.rs:10; assign unique explicit IDs

```

## The reminder a coding agent gets after three edits

```console
$ aristo nudge --event post-tool-use
{"hookSpecificOutput":{"additionalContext":"Aristo: 3 source edits since your last annotation. If any of them embodied a non-obvious decision (a chosen invariant, a refactor trap, an intentional-not-incomplete choice), capture it now with an `aristo::intent` while the rationale is fresh — see the aristo-authoring skill. Skip if the edits were purely mechanical.","hookEventName":"PostToolUse"}}

```
