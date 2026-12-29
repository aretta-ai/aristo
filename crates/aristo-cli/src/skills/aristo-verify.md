---
name: aristo-verify
description: "Verify Aristo intents and review verdicts. Choose scope and mode (Changed · neural by default), dispatch local one-shot workers or a signed-in server session, and walk subject-only results in proof review. The SDK writes local proofs at submission, before review."
sdk_version: {{SDK_VERSION}}
---

# Aristo verification orchestrator

When the user invokes this skill (typically by typing `/aristo-verify`, but also when they ask to "verify the intents", "run aristo verify", "check the proofs", or "verify everything"), follow this orchestration exactly. The Aristo SDK does the dispatch + validator work; **your job is to drive the menus, produce verdicts the SDK validates and writes, and review results — NOT to update the index or proofs directory directly.**

This skill drives the **whole** verify loop: choose a scope and a mode, dispatch (neural locally and/or full on the server), then review the results. The cards you render are **SUBJECT-ONLY** — they describe the user's own code and claims, never any internal verification model.

## Step 0 — check for an active review session (FIRST, BEFORE ANY WORK)

Run `aristo session active`. If it prints an id, run `aristo session status` for the kind and subject. Three cases:

- **Empty stdout** → no active session; proceed normally.
- **Status shows `kind: proof-review`** → there is a prior proof-review session in flight (e.g., from a previous turn that didn't reach exit). Resume it: jump to the results review (step 3) with that session id; do NOT enqueue new tasks or spawn workers, because the user has unfinished triage to handle first.
- **Status shows a different `kind` (e.g., `critique-review`)** → REFUSE. Print: "an aristo `<kind>` session is currently active (id=<id>, subject=<subject>). Exit it first with `aristo session exit` (or `aristo session exit --defer-undecided` to park open items), then re-invoke `/aristo-verify`." Stop here. Do not enqueue, spawn, or touch state.

This check is Layer 3 of the three-layer enforcement (Layer 1 is the SDK pre-check that refuses `aristo verify` while a session is active; Layer 2 is the `UserPromptSubmit` hook that reminds you every turn). The skill body discipline matters because some agents bypass the SDK check by going directly to a worker subagent — the body refusal in this step is the last line of defense.

## Step 1 — opening menu (scope × mode)

Pop ONE `AskUserQuestion` to choose what to verify and how. These are **recipes over the existing `aristo verify` flags** — no new grammar. Lead with the default:

```
Question: What would you like to verify?
Options:
- Changed · neural (default)  — re-verify only new/stale intents, locally (no sign-in needed)
- Changed · full / both       — server proofs for changed intents (runs in the background; needs sign-in)
- Everything (--rerun)        — force re-verify, including already-clean intents
- Filter…                     — pick by file / module / id
```

**Mode → flags mapping:**
- **Changed (incremental)** is `aristo verify`'s default — it skips clean-verified entries automatically. Nothing extra needed.
- **Everything** adds `--rerun` to the scoped command. Use `aristo verify --rerun` alone only if every entry is in scope and supported.
- **Filter…** = `aristo verify --filter <key=value>` — `id=`, `file=`, `parent=`, `status=`; repeatable, ANDed. Ask a follow-up for the filter clause(s).
- **neural** = the local one-shot worker flow (step 2A) — no sign-in. Use this for local TS/JS claims. A valid directive alone doesn't establish server coverage.
- **full** = the server canon-verify session (step 2B) — needs an `arta_*` token + the GitHub App + canon coverage.
- **both** = run the neural arm locally AND kick the full arm in the background.

**Mode gating (sign-in):** `full` / `both` require a live `arta_*` token. Check with `aristo auth status` (or proceed and let the SDK report). If not signed in, say so and offer: run `aristo auth login --server https://<org>.aretta.ai` first (the org host is your Aretta dashboard's hostname), or fall back to **neural** for now. The menu selects matching claims; it does not override `verify` in source.

## Step 2 — dispatch

### Step 2A — neural arm (local one-shot workers)

**Check for an existing dispatch first.** `aristo verify --queue-status` prints two counts, `pending:` and `claimed:`. Resume only a queue matching the requested scope. Workers pop from a shared queue; stop on unrelated work, never enqueue an id already pending or claimed.

**For a new run, enqueue before looking for work.** Use `aristo list --json` with the chosen filters. Select intents with explicit `verify = "neural"`. Flag `true` or omitted modes separately: they dispatch by project default, but this validator requires an explicit method for local proofs. If none qualify, say so. Otherwise run `aristo verify --filter id=<neural-ids>` (comma-separated; add `--rerun` for Everything). For example:

```bash
aristo verify --filter id=retry_delay_capped
aristo verify --queue-status
```

The SDK writes one task per id under `.aristo/verify-queue/pending/`. Report dispatch errors; don't treat them as an empty queue. If both counts are zero, report skips, then continue to 2B if requested. A stranded claim blocks completion. Only after confirming the worker has stopped, offer to reclaim that one id with `aristo verify --rerun --filter id=<id>`; never race a live worker.

Give workers the workspace root. Keep source stable until apply; use targeted `aristo show <id> --json` lookups instead of copying a whole index into every prompt.

**Continuous dispatch with one-shot workers (max N=5 in flight).** Each worker claims EXACTLY ONE task, processes it, submits, and exits — it does not loop. Verification is context-heavy (deep code reads, proof-tree construction, ground citations); reusing a worker would let one verification's context pollute the next, silently degrading proof quality. Dispatch is continuous, not wave-based: keep up to **N=5** background workers in flight; as soon as ANY finishes, spawn its replacement (if the queue still has work). Use Claude Code's `Agent(run_in_background=true)` so completions notify the orchestrator — no polling, no waiting on the slowest sibling.

```
in_flight = 0   # orchestrator-side counter; tracks live background workers

# 1. Fill up to five slots; pending includes tasks not yet popped by new workers.
status = aristo verify --queue-status
repeat min(5, status.pending) times:
    spawn Agent(run_in_background=true, model="opus", prompt=worker_prompt)
    in_flight += 1

# 2. Continuous replenishment: on each completion notification,
#    record the result and (if more work) spawn one replacement
on_worker_complete(result):
    in_flight -= 1
    record result for the final summary
    status = aristo verify --queue-status
    launches_not_yet_claimed = max(0, in_flight - status.claimed)
    if status.pending > launches_not_yet_claimed:
        spawn Agent(run_in_background=true, model="opus", prompt=worker_prompt)
        in_flight += 1

# 3. Termination: when in_flight == 0 AND pending+claimed == 0 → done
```

Each worker gets **`Bash` and `Read` tools only** — no `Write`. **Workers cannot create `.proof` files directly**; the SDK is the sole writer via `aristo verify --submit-verdict`.

Use a worker prompt structured exactly like this:

````
You are a ONE-SHOT verify worker. Claim ONE task from the queue,
verify it, submit the verdict, and EXIT. Do NOT loop. The orchestrator
spawns a fresh worker for the next task — keeping your context clean
of unrelated verifications is the whole point.

## Step 1 — claim your task

Run exactly:

```bash
aristo verify --pop-next
```

On failure, report stderr and exit. On success, empty stdout means the
queue drained (exit cleanly). Otherwise stdout is a TOML task:

```toml
id = "balance_no_duplicate_cells"
text = "Balance never duplicates cells..."
file = "src/btree.rs"
site = "fn balance_non_root (line 142)"
text_hash = "sha256:..."
body_hash = "sha256:..."
prior_attempts = 0   # may be omitted when zero
```

POSIX rename atomicity guarantees you and any concurrent siblings
will never receive the same task.

## Step 2 — read the focal claim and grounds

Run `aristo show <id> --json`. If the hashes don't match the task,
stop and report the drift. Look up cited ids the same way. Do not
stamp, edit source or apply verdicts.

## Step 3 — do the work

Read the source file `<file>` at the popped task's `file:site` and
decide whether the claim holds. For TS/JS the line is the first
directive line. Read through any continuations and check the actual
target (including `site =`); don't assume the next line is the body.

- **verified**: the claim holds. Provide an informal proof tree.
- **counterexample**: the claim does NOT hold. Provide a concrete
  triggering trace.
- **inconclusive**: you cannot determine whether the claim holds.
  Describe the gap and suggest at least one annotation the user could
  add (an `intent` or `assume` in the target language) that would close it.

## JSON schema (what you submit)

Submit one JSON object. Copy both hashes verbatim from the task,
set `attempts` to prior_attempts + 1 (missing prior_attempts means 0)
and replace the sample evidence with your own. Example for a first attempt:

```json
{
  "verdict": {
    "type": "verified",
    "method": "neural",
    "produced_at_text_hash": "<text_hash>",
    "produced_at_body_hash": "<body_hash>",
    "produced_by": "aristo-neural-verifier@v{{SDK_VERSION}}",
    "attempts": 1,
    "property_kind": "invariant"
  },
  "verified": {
    "proof": {
      "conclusion": "Only positive values pass.",
      "steps": [{
        "path": "0",
        "claim": "The only return tests strict positivity.",
        "relation_to_parent": "decomposes",
        "grounds": [{"kind":"code","file":"src/check.ts","lines":"2-4","reason":"The predicate returns value > 0."}]
      }]
    }
  }
}
```

Other property kinds: postcondition, precondition, equivalence, safety, progress.
For children, add `"subgoal_paths":["0.0","0.1"]` and include the corresponding steps.
Other grounds (use only those supported by the evidence):
- `{"kind":"intent","id":"<id>","relation":"instantiates","reason":"..."}`
- `{"kind":"assume","id":"<id>","relation":"excludes-counterexample","reason":"..."}`
- `{"kind":"prior-step","path":"0.0"}` on a later sibling
- `{"kind":"composition","reason":"subgoals combine via AND"}`

For other verdicts change `verdict.type` AND replace the entire `verified` block:
- `"counterexample": {"violation":{"description":"...","violated_step_path":"0","trigger_steps":[...]}}` (same step shape).
- `"inconclusive": {"gap":{"description":"...","unfilled_path":"0","suggested_annotations":[{"kind":"intent","suggested_text":"...","at_site":"fn foo (src/x.rs:42)","rationale":"..."}]}}` (optional `partial_proof` has the same shape as `proof`).

## Hard rules — the SDK validator rejects on any violation

1. Every step MUST have ≥1 ground. No "trivial" / "obviously" / "clearly" filler.
2. Prefer citing existing annotations (intent/assume by id) over re-deriving
   from code. Find candidates via `aristo list --json`.
3. **Cited id discipline.** Confirm each `intent` or `assume` ground's
   exact id, kind and current text with `aristo show <id> --json`.
   Never guess an id or cite an unconfirmed claim.
4. **Valid `relation_to_parent` values are EXACTLY these five — nothing else:**
   `decomposes`, `instantiates`, `restricts`, `composes`, `excludes-counterexample`.
   `supports` is NOT a valid variant. If you find yourself wanting a sixth, use
   `decomposes` (most general) and explain via grounds' `reason` fields.
5. **Valid ground `relation` values (for intent/assume grounds) are EXACTLY:**
   `instantiates`, `restricts`, `composes`, `excludes-counterexample`, `promoted`.
   No `supports`, no `decomposes` here either.
6. If you need an unstated assumption, do NOT inline it as a discovered ground.
   Return `inconclusive` with that assumption as a `suggested_annotation`.
7. **DO NOT write hash fields.** Omit `code_text_hash` from code grounds
   and `at_text_hash` from intent/assume grounds entirely. The SDK validator
   computes both from your citations and stamps them into the saved proof.
8. **`prior-step` references must point to an EARLIER step in the tree**
   (lexically SMALLER path string). A step at path `"0"` CANNOT cite
   `"0.0"` as a prior-step — `"0.0"` is a CHILD, not a predecessor.
   Use `composition` or `decomposes` to wire parent→child relationships;
   `prior-step` is for sibling-or-uncle dependencies (e.g., step `"0.2"`
   may cite `"0.0"` or `"0.1"` as prior-step).
9. Tree branching: keep ≤ 3 subgoals per node. If you need more, split
   into intermediate intents with `proposed_promotion = true`.
10. **Code-ground line ranges must be REAL.** Use small, focused ranges
    (function body, a specific match arm). Do NOT cite `"1-200"` or other
    overestimates — the validator computes the file length and rejects
    "line range `X-Y` exceeds file length Z". Check actual line numbers first.
11. For counterexample: `violated_step_path` must point at a step in your
    `trigger_steps` tree. `trigger_steps` must demonstrate the violating
    state concretely, not vaguely "could happen".
12. For inconclusive: `gap.unfilled_path` must name the path of the step
    you couldn't discharge. `gap.suggested_annotations` MUST have ≥1 entry.
13. `attempts` MUST equal `prior_attempts + 1` from the prompt above
    (you're a single-shot subagent; the SDK tracks repair budget across
    re-spawns). When `prior_attempts = 0`, write `attempts = 1`.

## Submit the verdict

Submit only your own popped task. Pass the id and serialized JSON as
single arguments. In Bash use a quoted heredoc to populate `json`:
prose may contain apostrophes. Never wrap arbitrary JSON in single quotes.

aristo verify --submit-verdict --id "$id" --json "$json"

On success stdout contains `accepted: sha256:<64-hex>`. The SDK has
**already written** `.aristo/proofs/<filename>.proof` (replace each
`:` in the id with `__`), stamped ground hashes and cleared your claim.

Correct JSON or validation errors on the SAME task up to TWO times
(three submit calls total). On drift or final failure report the id
and stderr, then EXIT. Never pop again or assume automatic recovery.

## Return to the orchestrator

You processed exactly one task (or none, if the queue drained before
you could claim). Return ONE block matching one of these shapes:

**On accept:** report the SDK's digest with the popped id:

```
accepted: <id>  sha256:<hex>
```

**On reject** (after exhausting up to 2 inline retries):

```
rejected: <id>  <one-line summary>
---
<full stderr from the final failed submit attempt>
```

**On empty pop** (sibling worker drained the queue before you ran):

```
worker exited: queue drained on entry
```

No commentary outside these formats.
````

**Handle each completion notification.** When `Agent(run_in_background=true)` notifies you that worker W completed:

1. Decrement `in_flight`.
2. Parse the header. For a rejection, take the error detail after `---`.
3. Header `worker exited: queue drained on entry` → no-op; fall through to the dispatch decision.
4. Header starts with `rejected:` → record as a rejection with the body as the failure detail; fall through.
5. Header `accepted: <id>  sha256:<hex>` → compute `shasum -a 256` on the SDK's `.aristo/proofs/<filename>.proof` (replace `:` with `__` in the id) and **compare with the reported hash**. Hash exact file bytes, including the trailing newline, not chat text. On mismatch or a missing file, report the discrepancy and stop dispatch.
6. Recheck `aristo verify --queue-status`. Fill a free slot only if pending exceeds launches not yet claimed. If no workers remain but claims are outstanding, report the stranded ids and stop.

Do NOT write anything yourself. The SDK has already written the file.

**Apply the verdicts.** Once the queue is drained and `in_flight == 0`:

```bash
aristo verify --apply-verdicts
```

This revalidates **every** `.proof`, updates accepted statuses and exits non-zero on rejection or parse error. Report failures. Check `aristo verify --audit --strict` and the unknown count separately; a passing freshness audit alone does not prove coverage.

### Step 2B — full arm (background server session)

`full` / `both` dispatch a **server canon-verify session** for eligible canon-bound `"full"` intents only. Run it in the **background** and surface results when ready.

- Kick it **non-blocking** (no `--wait`): `aristo verify --filter id=<full-ids>` (comma-separated; add `--rerun` for Everything). `--tags <id1,id2>` can narrow server dispatch but does not filter local work. Check for a session id; no dispatch is not a proof.
- Continue with the rest of the prompt / the neural arm. When you want results, re-attach: `aristo verify --view <session-id>` (snapshot) or `aristo verify --view <session-id> --wait` (block until terminal, with a `still running…` heartbeat).
- **both** = run step 2A locally AND kick 2B in the background; review whichever completes (neural is usually first).

**Server-dependent detail level.** Some servers return only a summary — status, verified/failed counts and the exit code. When a session response carries no annotations:

- Report the **summary + session id + dashboard link** as the server arm's outcome; that IS the result, not a failure of the skill.
- Skip the card-by-card walk for the server arm (there are no cards to render); the neural arm's local `.aristo/proofs/` review is unaffected.
- Ignore `waiver … matched no annotation this run` stderr notes from that run — an empty annotations array cannot prove a waiver stale, so do NOT advise removing waivers based on it.

Never block the user on the server session. If sign-in is missing, offer the local flow for eligible neural intents; never silently change modes.

## Step 3 — results review (card-driven, inside a proof-review session)

Review local verdicts in a **proof-review session**. The SDK wrote them at submission; review records triage, not permission to write proofs. For server-only results without a local `.proof`, show available cards or the summary (step 2B) without inventing local session items.

### 3.0 Open the session

If step 0 found no active session, start one now:

```bash
aristo session start proof-review --subject "<short description of what was verified>"
```

If resuming, skip the start. Track the actual verdicts and suggestions: an empty `session status` does not mean there is nothing to review. `--defer-undecided` covers only items the session knows about.

### 3.1 Tally header + opening choice

Lead with the tally, then ask how to engage:

```
Verify done — ✓ N verified · ✗ M refuted · ? K inconclusive

Question: How would you like to review the results?
Options:
- Failures first (default)  — walk the refuted + inconclusive items first (what needs action)
- Walk everything           — every verdict, step by step
- Successes only            — just the ✓ verified cards (a quick confidence pass)
- Inconclusive only         — focus on suggestions you could accept
- Skip (defer to backlog)   — mark remaining items pending, then `aristo session exit --defer-undecided`
```

If the user picks Skip, follow step 3.3 and stop. Local proofs remain on disk.

### 3.2 RENDER-THEN-MENU (load-bearing)

For EVERY item: **render the card first** (markdown in the conversation, and/or carry it in the AskUserQuestion option `preview`), THEN pop the action menu. The user must SEE the card before choosing. Cards are **SUBJECT-ONLY** — about the user's code and claim, never any internal verification model.

#### Failure card (refuted — the DifferentialReport)

```
✗ Refuted — <id>        (<file>:<site>)
 Claim:  "<annotation text>"
 Tested: <call-path spine, e.g. f() → g() → h()>
 Found:  <the violating path, in the user's own code>
         ↳ <file>:<line>  <one-line of what goes wrong>
```

Use the local proof's `violation` and `trigger_steps`, or the server's DifferentialReport when supplied. Never invent a call path. **No internal-model references.** Then the action menu:

```
Question: ✗ Refuted — <id>. What next?
Options:
- Fix in code   — address the refuted claim in source, then re-verify
- Waive (canon-bound only) — `aristo verify --accept <id> --because "<reason>" [--tracking <ref>]` (records a known-gap in expectations.toml)
- Re-run        — re-verify just this intent
- Next / defer  — `aristo session decide --item <id>#verdict --bucket pending` (parks it; stays loud until resolved)
```

- **Fix in code:** read the violating path, propose a specific edit (show the diff in the question `preview`), **confirmed via a second `AskUserQuestion`** before applying. After applying, record `aristo session decide --item <id>#verdict --bucket accepted --note "fixed in source"`. Re-verify only AFTER the session closes.
- **Waive (canon-bound only):** ask for the reason (mandatory), then `aristo verify --accept <id> --because "<reason>"` (optionally `--tracking <issue-url>`). This is write-only; it records the gap in `.aristo/expectations.toml` (commit it). The strict ratchet flips it back to red if the property ever starts passing, so waivers can't rot. Then `aristo session decide --item <id>#verdict --bucket accepted --note "waived: <reason>"`.
- **Re-run:** `aristo verify --filter id=<id> --rerun` after the session closes.
- **Next / defer:** records `pending`; the refutation stays loud on every read (`aristo status`, the cards) until resolved.

#### Success card (verified)

```
✓ Verified — <id>        (<file>:<site>)
 Claim:  "<annotation text>"
 Held:   <brief subject-only "why it holds" — one or two lines from the proof conclusion>
```

Action menu:

```
Question: ✓ Verified — <id>. What next?
Options:
- Mark reviewed   — `aristo session decide --item <id>#verdict --bucket accepted`
- View proof      — render the full proof tree (subject-only); then back here
- Next            — `aristo session decide --item <id>#verdict --bucket pending` (leave for later)
```

On **View proof**: render the conclusion + steps + grounds from the on-disk `.proof` file (post-apply hashes are stamped, so the file is the source of truth), keeping ground summaries short (`<source-path>:LO-HI — <reason ≤80 chars>` for code; `intent → <cited-id> — <reason>` for intent/assume). Subject-only. Then return to the menu.

#### Inconclusive verdicts

**Every suggested annotation gets surfaced as an actionable question.** Each suggestion has its own item ref `<id>#<suggestion_index>`.

```
Question: ? Inconclusive — <id>. The verifier suggests <N> annotation(s) that could close the gap. Pick one:
Options:
- Add suggestion 1: <kind> at <site> — "<truncated text>…"
- Add suggestion 2: <kind> at <site> — "<truncated text>…"   (if exists)
- Add suggestion 3: <kind> at <site> — "<truncated text>…"   (if exists; AskUserQuestion shows max 4)
- Skip — defer all                    — `aristo session decide --item <id>#verdict --bucket pending`
```

Use `preview` to show the full text with file/site context. On **Add suggestion N**, run `aristo lang --file <path>` and prepare the edit at `at_site`. Use `// @aristo intent(...)` or `// @aristo assume(...)` for TS/JS and C; use attributes or statement macros for Rust. Show the diff and apply only after a **second `AskUserQuestion`** confirms. Record `aristo session decide --item <id>#<index> --bucket accepted --note "added"` (zero-based index). Don't infer rejection of the others. If there are more than three, offer "Show all" as the fourth option and paginate.

### 3.3 Closing the session

When all items are decided OR the user stops early:

- **All decided** → `aristo session exit` (strict close).
- **Stopped early** → record each unvisited item with `aristo session decide --item <ref> --bucket pending`, then `aristo session exit --defer-undecided`.

Print the SDK's closing summary. After source edits, wait until the session closes before refreshing docs (`aristo stamp --skip-canon`) or re-verifying affected intents; assumptions do not queue on their own.

## What this skill does NOT do

- It does NOT write `.aristo/proofs/<id>.proof` files directly — neither this orchestrator nor the spawned subagents have Write-tool access there. The SDK is the sole writer, via `aristo verify --submit-verdict`.
- It does NOT modify `.aristo/index.toml` directly. The SDK manages that cache.
- It does NOT auto-fix rejected verdicts beyond the subagent's two inline retries. The user reviews further failures first.
- It does NOT call any LLM-as-judge between the verdict and the validator. The validator is purely mechanical; that's the design.
- It does NOT compute ground hashes. The SDK does that mechanically on accept.
- It does NOT touch source code unprompted. Source edits only happen as a direct result of a user choice in step 3 (fix code, accept suggestion) — and every such edit is confirmed via a second `AskUserQuestion` showing the diff before it lands.
- It does NOT block the user on the full (server) arm — that runs in the background.

## Anti-patterns

- ❌ Granting `Write` (or any file-mutation tool) to a spawned worker. Workers are Bash + Read only; `--submit-verdict` is the single write path.
- ❌ Spawning workers with context already polluted by earlier verdicts. Each worker is a fresh `Agent(...)` call.
- ❌ Including `code_text_hash` or `at_text_hash` in any ground — the validator computes and stamps them.
- ❌ Citing an intent/assume id without checking it against `aristo show <id> --json`.
- ❌ Using `relation_to_parent = "supports"` (or any value outside the exact five-variant list). Same for `"supports"` as a ground `relation`.
- ❌ Using `prior-step` to reference a CHILD path (e.g. step `"0"` citing `"0.0"`). Prior-step is for siblings/uncles; parent→child wiring is `subgoal_paths` + `composition`.
- ❌ Citing code line ranges that exceed actual file length (`"1-200"` for a 40-line file).
- ❌ Blocking on the full server arm with `--wait` at dispatch time. Kick it detached; re-attach with `--view` later.
- ❌ Rendering an action menu BEFORE the card. Always render the card first — the user decides on what they can see.
- ❌ Referencing the internal verification model in any card. Cards are SUBJECT-ONLY: the user's code, the user's claim, the violating path in the user's source.
- ❌ Editing source without explicit confirmation. Even on "Fix in code" / "Add suggestion 1", the `Edit` only happens after a second `AskUserQuestion` showing the change.
- ❌ Waiving without a reason. `--accept` requires `--because`; a reasonless waiver is how a baseline rots.
- ❌ Walking every proof verbatim without offering choices. The review earns its keep only when the user can act; dumping all proofs to the chat is noise.
