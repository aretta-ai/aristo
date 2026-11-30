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
→ Walking source from [..] …
→ Found 15 annotations
warning: skipping src/posting.rs:10: statement marker has no following statement to cover
warning: skipping src/audit.rs:1: duplicate id `entry_has_owner`, also at storage/store.c:11; each id must appear at most once
warning: skipping src/audit.rs:8: identical to the claim at src/audit.rs:10 (same file, site and text); give each its own explicit `id`
warning: skipping src/audit.rs:10: identical to the claim at src/audit.rs:8 (same file, site and text); give each its own explicit `id`
warning: skipping storage/store.c:11: duplicate id `entry_has_owner`, also at src/audit.rs:1; each id must appear at most once
→ Skipped 5 annotation(s) due to validation errors above
→ Checking for parent-link cycles
  • aret_jxh75tjj: archived orphan proof → .aristo/archive/proofs/aret_jxh75tjj.proof
  status (from .aristo/proofs/): fresh: 1, stale: 4, refuted: 0, unverified: 5
warning: closed_period_is_final (src/posting.rs): parent `period_closes` names no claim
→ canon-match: skipped (disabled via aristo.toml `[canon] enabled = false`).

ok: stamped 10 annotations into .aristo/index.toml

```

## Every claim and its status

```console
$ aristo list
  amounts_fit                              assume  verify=-       status=unknown
  aret_v236c01ed9de581dee497c9130eddc0c3f  intent  verify=neural  status=unknown
  aret_v29afff175039b8b70ed8a564542574d67  intent  verify=neural  status=unknown
  closed_period_is_final                   intent  verify=true    status=unknown
  entries_are_immutable                    intent  verify=true    status=stale  WARN
  fee_added_once                           intent  verify=neural  status=stale  WARN
  ledger_balances                          intent  verify=neural  status=neural
  report_lists_accounts                    intent  verify=neural  status=stale  WARN
  rounding_is_half_even                    intent  verify=false   status=stale  WARN
  write_is_flushed                         intent  verify=true    status=unknown

10 annotations  (9 intent / 1 assume)

```

## One claim in full

```console
$ aristo show ledger_balances
ledger_balances (intent)
  status:    neural
  verify:    neural
  file:      src/ledger.rs
  site:      fn post (line 9)
  covered_region: function
  text_hash: sha256:ad8e1b1f606095eb30df051248a37cd6664c2554098118d105db8cd922439266
  body_hash: sha256:5096bd68dc1d5c1a76a31e01b3ccf8d692ffcb31ab2bbcdb3524e38cd6882c76

  Text:
    debits equal credits after every post

  Children (annotations with parent = "ledger_balances"):
    amounts_fit  (assume, status=unknown)
      src/ledger.rs  - fn limit (line 20)
    entries_are_immutable  (intent, verify=true, status=stale)
      src/ledger.rs  - fn amend (line 15)

```

## The project at a glance

```console
$ aristo status

Aristo SDK v[..]
  Default verify:    "neural"

Annotations:
  Total:             10
  By kind:           intent=9   assume=1
  By verify level:   neural=5   test=0   full=0   true=3   false=1
  By status:         neural=1   stale=4   unknown=5

Verification rate (verified / total per pipeline):
  neural:            1 / 5 (20.0%)
  test:              0 / 0 (n/a)
  full:              0 / 0 (n/a)

Tier:
  Score:             0.150  (visible)
  Tier:              Apprentice

Index health:
  schema_version: 1 (current)

Canon binding:
  Status:            disabled (`[canon] enabled = false` in aristo.toml)

For per-annotation diagnostics, run `aristo stamp` (or `aristo list --filter status=<state>`).

```

## Check the wording and the links

```console
$ aristo lint --check
? 1
error: 1 lint finding (error severity)
  • closed_period_is_final (src/posting.rs:[..]): dangling_parent (parent `period_closes` names no claim)

```

## Apply the proofs on disk

```console
$ aristo verify --apply-verdicts
? 1
applied: 1/5 verdict(s) (4 rejected, 0 unparseable).
error: [..]/.aristo/proofs/entries_are_immutable.proof: verdict rejected (1 check(s) failed):
  • verdict.method: focal entry has verify=true/false; only verify=neural/test/full entries accept a method-bound proof

error: [..]/.aristo/proofs/fee_added_once.proof: verdict rejected (1 check(s) failed):
  • verdict.produced_at_body_hash: differs from current index body_hash; entry code drifted since verification

error: [..]/.aristo/proofs/report_lists_accounts.proof: verdict rejected (1 check(s) failed):
  • verdict.produced_at_body_hash: differs from current index body_hash; entry code drifted since verification

error: [..]/.aristo/proofs/rounding_is_half_even.proof: verdict rejected (1 check(s) failed):
  • verdict.method: focal entry has verify=true/false; only verify=neural/test/full entries accept a method-bound proof


```

## Ask for what is still unverified

```console
$ aristo verify
ok: 0 annotations verified, 3 skipped (2 documentation-only, 1 already clean).
→ 7 entries pending neural verification — enqueued under .aristo/verify-queue/pending/.
  In Claude Code (or another agent with the aristo-verify skill installed), run:
    /aristo-verify
  to produce verdicts for each pending entry. The skill writes .aristo/proofs/<id>.proof
  files; run `aristo verify --apply-verdicts` to validate and apply them to the index.

```

## Render the claim pages

```console
$ aristo doc

→ Reading .aristo/index.toml … ok (10 annotations: 9 intent, 1 assume)
→ Generating per-annotation markdown to .aristo/doc/ …
  • Wrote: .aristo/doc/amounts_fit.md
  • Wrote: .aristo/doc/aret_v236c01ed9de581dee497c9130eddc0c3f.md
  • Wrote: .aristo/doc/aret_v29afff175039b8b70ed8a564542574d67.md
  • Wrote: .aristo/doc/closed_period_is_final.md
  • Wrote: .aristo/doc/entries_are_immutable.md
  • Wrote: .aristo/doc/fee_added_once.md
  • Wrote: .aristo/doc/ledger_balances.md
  • Wrote: .aristo/doc/report_lists_accounts.md
  • Wrote: .aristo/doc/rounding_is_half_even.md
  • Wrote: .aristo/doc/write_is_flushed.md
  (10 files written, 0 unchanged)

ok: doc artifacts updated.

Next steps:
  • Enable the `aristo_doc` cargo feature in your Cargo.toml:
        [features]
        default = ["aristo_doc"]
  • Or run `cargo doc --features aristo_doc` to render docs with annotations.
  • Optional: add `#[doc = include_str!(".aristo/doc/_summary.md")]`
    above your crate's `//!` doc to render the project-level summary.

```

## The reminder a coding agent gets after three edits

```console
$ aristo nudge --event post-tool-use
{"hookSpecificOutput":{"additionalContext":"Aristo: 3 source edits since your last annotation. If any of them embodied a non-obvious decision (a chosen invariant, a refactor trap, an intentional-not-incomplete choice), capture it now as an Aristo intent while the rationale is fresh: `aristo lang` shows the syntax for this repository's language, and the aristo-authoring skill says what is worth capturing. Skip if the edits were purely mechanical.","hookEventName":"PostToolUse"}}

```
