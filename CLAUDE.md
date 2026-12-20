# CLAUDE.md — Aristo working agreement

**This file is law.** Every Claude Code session in this repo MUST read this file before touching code, and MUST obey every rule below. These rules are not aspirational — they are how we work. Violating any of them is grounds for the user to revert your change.

If you find yourself rationalizing an exception ("just this once," "the rule doesn't really apply here"), STOP. The rule applies. If the rule is genuinely wrong, surface that to the user and propose a CLAUDE.md edit — do not silently bypass it.

---

## §1. Commit size — small or medium ONLY

- **Large commits are FORBIDDEN.** No exceptions.
- Heuristic: if the diff exceeds ~200 changed lines OR touches more than ~5 files for unrelated reasons, SPLIT IT.
- One logical change per commit. If the message needs the word "and," it is two commits.
- The only allowed "wide" commit is a mechanical, atomic refactor (e.g. a project-wide rename) that is trivially reviewable as a single operation. Surface these to the user before making them.

## §2. Commit messages — semantic / conventional

Required prefix from this exact set:

| Prefix | Use for |
|---|---|
| `feat:` | new user-visible functionality |
| `fix:` | bug fix |
| `refactor:` | code change that neither fixes a bug nor adds a feature |
| `perf:` | performance improvement, no behavior change |
| `docs:` | documentation only (including this file, README, CHANGELOG-only edits — but see §3) |
| `test:` | tests only |
| `build:` | build system, dependencies, `Cargo.toml`, workspace config |
| `chore:` | housekeeping that doesn't fit above |
| `ci:` | CI / GitHub Actions config |

Optional scope in parens: `feat(macros): ...`, `fix(cli): ...`, `build(workspace): ...`.

**Banned messages:** `wip`, `stuff`, `updates`, `misc`, `fixes`, `progress`, `more changes`. Say what changed.

## §3. CHANGELOG.md — one line per commit, in the same commit

- **Every commit MUST add at least one bullet** to the `## [Unreleased]` section of `CHANGELOG.md`, describing what changed in customer-facing language.
- The CHANGELOG bullet ships **in the same commit** as the code change. Never a separate "update changelog" commit.
- Format: `- <area>: <what changed and why a user cares>`. Examples:
  - `- macros: \`#[aristo::intent]\` now accepts multi-line text without escaping.`
  - `- cli: \`aristo verify --audit\` exits non-zero on stale/refuted proofs for CI gating.`
- At release: promote `## [Unreleased]` to `## [vX.Y.Z] — YYYY-MM-DD`. The `[Unreleased]` block must read coherently as a release-note draft when scanned end-to-end.

## §4. Test-first — no test, no claim of correctness

- **Write the test BEFORE the implementation**, as far as possible. Goal: surface ambiguity. If you cannot write the test, you do not yet know what you are building — go clarify before writing code.
- **NO TEST = NO CLAIM OF CORRECTNESS.** "Should work," "looks right," "compiles," "I checked it manually" are all NOT correctness. The bar is: a test demonstrates the behavior, the test passes, the test is committed alongside the code.
- The TDD inner loop is local; what gets committed is always green:
  1. Write failing test → run it → confirm it fails for the right reason.
  2. Write implementation → run test → it passes.
  3. Run the full check suite (§6).
  4. Commit (test + impl + CHANGELOG bullet, all together).
- **Scenario-level extension** (per §12A): at the start of every slice, the spec scenarios that define the slice's success criterion get promoted from `_pending/`|`_blocked/` to `active/` BEFORE any impl is written. Those scenarios are the slice's red tests at the spec level; unit tests are the slice's red tests at the function level. Both feed §4's "red → green" loop.

## §5. Autonomous diagnosis when coverage is good

- When the area you are touching has good test coverage, **diagnose and fix problems autonomously**. Read the failure, form a hypothesis, test it, iterate. Do not punt to the human after a single failure — that is what the test suite is for.
- When coverage is thin and behavior is ambiguous, **stop and surface the ambiguity** to the user before guessing. Better to ask than to encode the wrong invariant.

## §6. Every commit passes ALL checks

Before `git commit`, you MUST run and pass:

```sh
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

- All four MUST be green. If clippy fires a warning, fix the root cause — do NOT add `#[allow(...)]` without first asking the user whether the lint should be suppressed for this case.
- If a pre-commit hook fails, FIX THE ROOT CAUSE. Never use `--no-verify`. Never use `--no-gpg-sign` unless the user explicitly asks for it.
- A failed pre-commit hook means the commit DID NOT happen. After fixing, create a NEW commit — never `--amend`, because `--amend` would modify the previous commit.

## §7. No hacky fixes — refactor before patching

- Architect for **maximal code reuse**. If you find yourself copy-pasting, factor.
- If a clean fix demands a refactor that touches files outside the immediate change, **STOP and surface it to the user** for a decision before proceeding. Do not silently widen the blast radius of a small change.
- "Hacky" includes: special-casing a single caller instead of fixing the abstraction; adding a flag to opt out of a buggy behavior instead of fixing it; copy-pasting a function and tweaking one line.

## §8. Small batches — ship fast, ship incomplete, ship green

- Cycle: **choose task → write test → implement → pass test → commit → push**. End every cycle with a green build pushed to origin.
- It is OK — and expected — to ship an **incomplete feature** with a clearly-labeled `unimplemented!("<what's missing and why>")`. Better than waiting until the whole feature is done.
  - Every `unimplemented!()` MUST have an explanatory message. Bare `unimplemented!()` is forbidden.
  - Every `todo!()` and `unimplemented!()` is tracked: when introducing one, add a CHANGELOG bullet noting the gap and a corresponding entry in `docs/ROADMAP.md` if the gap is non-trivial.
- Do NOT accumulate multiple half-done features in the working tree. Finish one slice (or land it with explicit `unimplemented!()` markers) before starting another.

## §9. Plan-driven — work from `docs/ROADMAP.md`

- All work is governed by a top-level plan. The active plan lives in `docs/ROADMAP.md` (or, for a specific phase, `docs/PHASE-N-PLAN.md`).
- **Before picking a task, check the plan** to ensure it is the next-most-valuable work — avoid local minima driven by what is currently on screen.
- If the plan is silent on what to do next, **surface that gap** to the user and propose a plan update before coding speculatively.
- The Phase 0 design archive (decisions, surface, mockups) lives in the parent repo at `../docs/`. When in doubt about behavior, the design archive overrides intuition. Authoritative files:
  - `../docs/DECISIONS.md` — every locked design decision with rationale.
  - `../docs/TOOLS.md` — current surface (commands, macros, config).
  - `../docs/mockups/12-phase-1-architecture/` — workspace + skills layout this repo implements.

## §10. Annotation discipline — dogfood rule

From slice 6 onward (the moment `aristo-macros` ships), **we annotate Aristo's own source as we write it.** Aristo is its own first user; the friction we feel here is the friction every user will feel.

The rule is restrained, not exhaustive:

- `#[aristo::intent(...)]` and `#[aristo::assume(...)]` document **high-level invariants and properties** that, if violated, would cause silent correctness bugs. They are **not** a replacement for normal Rust doc comments — they **supplement** them.
- **Apply to:**
  - Functions whose correctness depends on a non-obvious invariant
  - Modules / structs / traits that uphold a system-wide property
  - Anywhere a regression would cause a silent correctness bug rather than a loud panic / type error
- **Don't apply to:**
  - Trivial getters / setters / `From` impls / `Display` impls
  - Pure data containers (a struct with three `pub` fields and no methods)
  - Anywhere the function name + signature already says everything
- **Aggressive when in doubt.** We can always relax the rule later; we cannot retroactively recover the experience of having lived with it.
- Once `aristo install-skills` is in place (slice 13), the **authoring skill writes intents — don't hand-write them.** Hand-writing exists only in the window between slices 6 and 13, deliberately short so we feel the gap the skill closes. The backfill commit at the start of milestone B sweeps slices 1–5 schema crates using the skill (don't hand-write the backfill — that's part of the skill test).

## §10A. Skill-feedback loop — PHILOSOPHY.md + cases (active development; design dated 2026-05-16)

**Status:** designed but not yet wired (lands in milestone D, see ROADMAP). Listed here so the design survives any context reset before the implementation lands.

The authoring skill (and future skills: mining, neural-verify, review) is taste-driven and we're bootstrapping that taste from scratch. The system has TWO living artifacts per skill:

- **`crates/aristo-cli/src/skills/<skill>-philosophy.md`** (the canonical PHILOSOPHY.md) — distilled principles, P-tagged (e.g. `P-VERIFY-OFF-WHEN-COVERED`), each with one-line rule + rationale paragraph + linked example cases. Modeled on Rust API Guidelines / OpenAI Model Spec / Chicago Manual of Style. Anti-patterns first; principles can be drafts; user can write principles directly without waiting for cases. **This is the only feedback artifact the skill itself loads** (alongside its SKILL.md body, via `include_str!`) — so it lives **in-crate** and ships in the published tarball. (It used to live under `.aristo/feedback/<skill>/`, but `include_str!` can't reach outside the crate root at publish time — moved 2026-05-29.)
- **`.aristo/feedback/<skill>/cases/<date>-<slug>.md`** — audit-trail evidence per feedback round: original (skill-generated), better (per user), why, candidate_principle. Each case file stays as historical record + regression eval (dev-only, not shipped); the principle distilled from it lives in the in-crate PHILOSOPHY.md.

**REFLECTION protocol** (triggered at milestone close + on-demand):
1. Read recent open cases for the skill.
2. Group by candidate_principle (or new draft principle).
3. Refine PHILOSOPHY.md: add new P-, sharpen existing ones, retire stale.
4. For each case, verify it now maps to a principle. Mark superseded; keep file as regression evidence.
5. Commit the PHILOSOPHY.md diff with a message linking the case files it addresses.

**Frequency calibration:** start frequent (every milestone, possibly more often). Track diff size — when REFLECTION starts producing tiny diffs, the philosophy is stabilizing and cadence drops to "as needed." Three reflections in we'll know the shape.

**End-of-milestone-C action item:** surface every #[aristo::intent] added in slices 14–17 (hash + id + walk + cycle + index + stamp), capture user feedback on each as cases, draft initial PHILOSOPHY.md for `aristo-authoring`. This is task #35 in the session task list.

## §11. Release cadence — milestone version bumps

The roadmap (`docs/ROADMAP.md`) groups slices into milestones. Each milestone closes with a workspace version bump and a git tag — the project gains a real release cadence instead of one big-bang publish.

- **Last commit of every milestone:** `chore(release): v0.0.X` (or `v0.X.0` per the roadmap's MVP cutoff).
  - Bumps `[workspace.package] version` in the root `Cargo.toml`.
  - CHANGELOG: promote the `## [Unreleased]` block to `## [v0.0.X] — YYYY-MM-DD`, add a fresh empty `## [Unreleased]` heading above it.
  - Commit body lists the milestone's slices (so the tag message is self-contained for `git show v0.0.X`).
- **Tag immediately after** the release commit lands on `main`:
  - `git tag -a v0.0.X -m "Milestone X — <one-line summary>"`
  - `git push origin v0.0.X`
- **Versions are dense and small.** v0.0.2 → v0.0.3 → ... → v0.0.8 → v0.1.0 (MVP). Don't skip numbers; don't lump multiple milestones into one bump.
- Mid-milestone hotfixes — a fix landing in milestone E that must ship before E completes — get a patch bump (e.g. v0.0.5.1 while E is heading to v0.0.6). Rare; should be the exception, not the rule.
- **Milestone-close gate** (per §12A): before tagging `vX.Y.Z`, verify every scenario any slice in the milestone promised to promote is in `active/` and passing. Any slip surfaces explicitly — either land it in scope or move the promise to the next milestone with the user's sign-off (and a corresponding `_blocked/README.md` update).

## §12. Specifications are the truth — never rewrite to match impl

**This rule is non-negotiable.** Caught and added 2026-05-16 after an audit showed ~60% of scenario promotions (slices 10–19) had silently rewritten the pre-written spec to fit Phase-1 implementation reality. The spec disappeared from the repo in the major-rewrite cases; the test suite became a tautology.

The pre-written scenarios in `crates/aristo-cli/tests/cmd/_pending/`, the mockups in `../aretta-sdk/docs/mockups/`, and the decisions in `../aretta-sdk/docs/DECISIONS.md` + `../aretta-sdk/docs/TOOLS.md` are **THE SPEC**. They are the source of truth for what every CLI command does. They are NOT editable to match what the implementation happens to do today.

**Promotion `_pending/` → `active/` is byte-for-byte.** The only allowed alterations are trycmd wildcards (`[..]`, `[EXE]`) for fields that legitimately vary (timestamps, byte counts, file paths). Wildcards are NOT a license to paper over output-format differences.

**When implementation diverges from spec:**

- **DO close the gap in the implementation.**
- **DO NOT** silently adjust the scenario, mockup, or design doc to match.
- **DO NOT** ship an adapted "Phase 1 subset" version under the original filename — that mutates the spec out of existence.
- **DO NOT** delete a `_pending/` scenario because "trycmd can't easily express it" — the spec stays put; if needed, the fixture (`.in/`) does the expressing.
- **ANY** exception requires explicit human signoff. Raise the conflict; document the agreed change in this CLAUDE.md or the design archive; then update the spec. The sequence is: raise → sign off → amend spec → implement.

**Authorized prior exceptions:**

- The `intent!()` → `intent_stmt!()` rename in slice 11 was a Rust E0428 force (function-like and attribute proc-macros can't share a name). User accepted; design archive updated.
- The slice-28 `_pending/doc_first_run.md` mockup-to-scenario conversion had two authoring bugs: (a) `[..]` on a standalone line where snapbox 0.6.24 requires `...` for multi-line skip; (b) two annotation-listing lines (`cells_extracted_*` vs `cell_array_*`) in an order that contradicts `BTreeMap` lexicographic iteration of `AnnotationId`. Both are conversion errors against the authoritative design intent (`IndexFile.entries: BTreeMap<…>`); no documented behavior changes. User accepted Session B's surface 2026-05-18; design archive mockup updated in parallel commit.
- The slice-31 `_pending/stale_preflight_on_badge.md` scenario carried two trycmd-realism drifts surfaced during promotion: (a) the embedded `aristo stamp` mockup output (`ok: [..] annotations stamped, 0 ids assigned.`) was written before slice 17 locked the verbose `→ Walking … / → Found … / … / ok: stamped [..] annotations into [..]` format — amended to `... ok: stamped [..] annotations into [..]` using snapbox's multi-line skip; (b) the stdout sub-scenario (block 3) assumed per-block sandbox isolation, but trycmd uses one sandbox per `.md` file — the prior block's `aristo stamp` refreshes the index, so block 3's freshness warning becomes state-dependent. Amended block 3 to use `...` for the leading advisory section, locking only the `<svg [..]` / `</svg>` framing. No documented behavior changes; both are mockup-vs-trycmd authoring drifts. User accepted Session B's surface 2026-05-18 under the same authorized-exception policy as Resolution A.
- `_pending/lifecycle_paid_sync_binding.md` line 7 offered `--token <env-var>` as the non-interactive activation path. The operator ruled on 2026-09-15 that `aristo auth login` is GitHub OAuth only (`--token` / `--stdin` removed; CI reads `ARETTA_TOKEN` from the environment and never touches the store), so the sentence now names only the fixture-credential path. No documented behavior of the scenario changes; the activation mechanism was never part of its assertions.
- Tier vocabulary in scenarios. The operator ruled on 2026-09-15 that no plan, trial or credit exists on either side, so no user-facing text names a tier. `active/lifecycle_ci_gates.md` line 97 (`Auth: no token (free-tier mode)`) now reads `Auth: not signed in`; `_pending/lifecycle_paid_sync_binding.md` lines 10–15 now show the required `--server`/`--repo` login form and drop `(Pro tier)`. The scenarios' assertions about gating and binding are unchanged.
- One token per org (operator's ruling, 2026-09-15): an `arta_*` token is an org grant, so `aristo auth login` takes `--server` only. `_pending/lifecycle_paid_sync_binding.md` lines 10–12 drop `--repo` and print the server the login was made at; a sentence notes that canon calls go to the repo-prefixed routes and are mock-tested until the conductor serves them. Assertions unchanged.
- Tier vocabulary, end to end (operator's ruling, 2026-09-15): no plan, trial, quota or credit exists on either side, so no scenario names one. `active/lang_detect_rust.md` line 33 drops `(paid tier)` from the `"full"` row; the pending/blocked verify scenarios' `→ Running verification (free tier; local skills only)` lines read `(local skills only)`; `_pending/status_full_output.md` loses its `Tier:` and `Quota:` lines; `_pending/b5b_state_verified.md` line 12 drops `(Pro tier, … credits remaining)`; prose says "local skills" / "the server" instead of free/paid tier. The scenarios' assertions about behavior are otherwise unchanged.
- `verify --check` removed (operator's ruling, 2026-09-15): the flag never had behavior (`let _ = check`), so `active/lifecycle_ci_gates.md` invokes `aristo verify --strict` where it invoked `aristo verify --check --strict`, and `active/verify_filter_rerun.md` drops `--check` from its two composition lines; the expected output is byte-identical.
- Removed surface swept from the deferred scenarios (2026-09-16, extends the 2026-09-15 rulings): `aristo verify --check` → `aristo verify` in `_pending/b5b_shallow_clone_pending_deepen.md`, `_pending/b5b_state_orphan.md`, `_pending/b5b_state_stale.md`, `_pending/verify_default_skips_clean_entries.md`, `_pending/verify_free_tier_downgrade.md`, `_blocked/verify_false_skipped.md`; `aristo index` → `aristo stamp --skip-canon` in `_pending/show_error_paths.md`, and `_pending/stale_index_preflight.md` names `aristo stamp` as the one refresh command; "on this tier" / "on every tier: free, paid, audit-only" / "on tier alone" prose dropped from `_pending/verify_default_skips_clean_entries.md`, `_pending/verify_free_tier_downgrade.md`, `_blocked/verify_false_skipped.md`. `_blocked/index_standalone.md` is deleted: it specified only the removed `aristo index` command, whose walk is what `aristo stamp --skip-canon` runs. The scenarios' assertions are otherwise unchanged.
- `aristo stamp` renders the doc artifacts (operator's ruling, 2026-09-17): a stamped tree passes `aristo doc --check` as is when `[doc] commit_artifacts` is on. `active/doc_check_fails.md`'s prose no longer describes the drift as "ran `aristo stamp`, but forgot `aristo doc`"; it names committing without either. The scenario's commands, output and exit code are unchanged.
- `aristo status` names the book and the checkout (operator's ruling, 2026-09-18): the canon block gains `Answered by: <server> / <repo>` (from `.aristo/canon-matches.toml`'s `__meta__`, or `— (no canon match recorded yet)`) and `This checkout: <owner/repo>` (from git or `ARISTO_REPO`), both offline. `active/lifecycle_ci_gates.md` line 98 gains the two lines after `Auth:`; the checkout value is `[..]` because the sandbox's git ancestry is not the scenario's subject. Every other line and the exit code are unchanged.
- TypeScript and JavaScript are supported languages (maintainer sign-off: adwait, review of the TypeScript stack, 2026-12-20). `active/lang_unsupported.md` lines 11–12 read `Aristo supports: Rust, C, TypeScript/JavaScript.` and `Planned: Python, Go.` instead of listing TypeScript as planned. The command, the exit code and the detection error are otherwise unchanged.
- Pi as a sixth agent (maintainer sign-off: adwait, review of the Pi target, 2026-12-20). `active/install_skills_list_agents.md` gains one row after `antigravity`: `• pi — project-only skills in .pi/skills/ + .pi/extensions/aristo.ts`. The other rows, the scope note and the exit code are unchanged.
- Agent-neutral verification advice (maintainer sign-off: adwait, review of the Pi target, 2026-12-20). After enqueuing neural entries, `active/lifecycle_ci_gates.md` lines 55–57 and `active/ts_neural_round_trip.md` lines 27–29 no longer tell the user to run `/aristo-verify` in Claude Code or say that the skill writes proofs. They say to run the aristo-verify skill in your agent, that the SDK writes accepted verdicts when they are submitted, and that `aristo verify --apply-verdicts` revalidates proofs and refreshes the local cache. Where Pi or Claude Code project skills are installed, the advice names their command instead. The queue, the commands and the exit codes are unchanged.

**If a scenario can't be promoted yet** (Phase 2 server dependency, hard architectural blocker), it stays in `_pending/` with its content preserved verbatim. Defer scenarios, never spec content.

**Failure modes this rule prevents:**

- The spec gradually mutates to match each successive impl, ending in nothing being checked.
- Implementation gaps get hidden as "Phase 1 subset" annotations that nobody comes back to.
- Future contributors lose the design intent because the only place it was recorded (the active scenarios) was rewritten away.
- The test suite stops being a fidelity check and becomes "the code does what the code does."

**Operational test:** when about to edit a scenario file, mockup, or design doc to match what the impl produces, STOP. The discipline says fix the impl, not the spec. If the impl can't be fixed in scope, surface the conflict.

## §12A. Slice-startup protocol — promote the spec FIRST

Counterpart to §12. Specs are the truth; this section says **when** to promote them: at the **start** of a slice, not the end.

**Before writing any implementation for a slice (or starting a milestone):**

1. **Identify the scenarios that define success.** Walk `crates/aristo-cli/tests/cmd/_pending/` and `_blocked/` for scenarios that match the slice's deliverable. Cross-reference `docs/ROADMAP.md` (every slice row's "Promotes X, Y" column) and the design archive (`../aretta-sdk/docs/mockups/`, `TOOLS.md`).

2. **Promote those scenarios to `active/`.** Byte-for-byte. If freshly extracted from a mockup, apply A2.2 mechanical wrapping (opening fence tagged `console`, trailing blank line before closing ```; see `scripts/fix_trycmd_eol.py`). Add `.in/` sandbox fixtures if the spec requires inputs (source files, pre-built index, etc.) — fixture content is test-runner machinery, not spec content.

3. **Watch them fail.** The promoted scenarios are now red. The slice's success criterion is now a concrete, measurable artifact: *"this slice ships when these scenarios go green and §6 checks pass."*

4. **Implement to make them pass.** §4 (test-first) still applies to unit tests; both can be written red before code. Don't write impl that doesn't move at least one red scenario toward green.

5. **Slice closes only when every promoted scenario is green AND the unit tests are green AND §6 checks pass.** No "shipped slice 20 but `lint_check_fail.md` is still in `_pending/`" — if the slice's spec is still pending, the slice isn't done.

**Milestone close (per §11) extends the same rule:** before tagging `vX.Y.Z`, verify every scenario any slice in the milestone promised to promote is in `active/` and passing. If something slipped, surface it explicitly; either land it in scope or move the promise to the next milestone with sign-off.

**Why this works:**
- Success criterion is concrete, not "felt." You can't fool yourself into thinking a slice is done.
- Slice scope gets pinned at the start (which scenarios are in vs out), preventing both scope creep and silent under-delivery.
- Coupled with §12, this prevents the "I'll rewrite the scenario at the end to match what I built" anti-pattern by **forcing the spec into the `active/` suite BEFORE the impl exists** — there's literally nothing for the impl to "match against" except the unedited spec.
- Dogfooding feeds naturally: the SDK's own scenarios become the eval set; failures pinpoint regressions immediately.

**When a scenario is NOT promotable at slice start:**
- If it depends on infrastructure another slice owns, it stays in `_blocked/` with explicit "blocking on slice X" mapping in `_blocked/README.md`.
- If it requires Phase 2 surface, it stays in `_pending/`.
- The slice's spec is the SUBSET it CAN cover; everything else is explicit deferral, surfaced to the human at slice start, not after the fact.

**Operational test:** when starting a slice, the FIRST commit should be (or include) the `_pending/`|`_blocked/` → `active/` promotion of the slice's scenarios. If the first commit is impl code, that's a §12A violation; the spec hadn't been promoted yet, so the slice was scoped by what felt buildable, not by what the spec demanded.

---

## Definition of Done

A change is "done" only when ALL of the following hold:

1. ✅ A test demonstrates the new or changed behavior, AND that test passes.
2. ✅ `cargo fmt --check`, `cargo check --workspace --all-targets`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` all pass.
3. ✅ `CHANGELOG.md` `[Unreleased]` has a one-line entry describing the change.
4. ✅ The commit is semantic (per §2) and small or medium-sized (per §1).
5. ✅ The commit is pushed to `origin`.

Skipping ANY of these = NOT done. Do NOT claim completion to the user until all five hold.

---

## Anti-patterns — DO NOT DO THESE

- ❌ "I'll add the test after I see if this works."
- ❌ "It compiles, so it should be correct."
- ❌ "Let me bundle these three changes into one commit."
- ❌ Updating `CHANGELOG.md` in a separate commit from the code.
- ❌ Suppressing a clippy warning instead of fixing it.
- ❌ Adding speculative abstractions, config knobs, or plugin points before a second concrete case demands them.
- ❌ Bare `unimplemented!()` or `todo!()` with no message.
- ❌ Patching around a design problem instead of fixing it.
- ❌ Force-pushing without explicit user permission.
- ❌ Using `git commit --amend` to fix a failed pre-commit hook (the original commit didn't happen — make a NEW commit).
- ❌ Marking work "done" with any of the §6 checks unrun or any of the Definition of Done items unchecked.

---

## When in doubt

Ask the user. The cost of a clarifying question is low; the cost of encoding the wrong invariant is high. The exceptions to "ask the user" are §5 (autonomous diagnosis on well-covered code) and the user explicitly telling you to work without stopping for clarifications — in which case make the reasonable call and continue, but flag any decision you'd normally have asked about.
