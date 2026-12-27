---
name: aristo-critique
description: "Agentic prose-review of aristo annotations. Reads `.aristo/critique-queue/pending/<id>.toml` task files (each is self-contained — embeds the focal annotation + sibling/parent texts; no source reads needed). Workers loop on `aristo critique --pop-next` to claim one task at a time, submit categorized findings via `aristo critique --submit-findings`, and exit when the queue drains. The SDK is the sole writer of `.aristo/critiques/<id>.critique` files."
sdk_version: {{SDK_VERSION}}
---

# Aristo critique orchestrator

When the user invokes this skill (typically by typing `/aristo-critique`, or asking to "critique the annotations" / "review the prose"), follow this orchestration exactly. **Your job is to produce findings the SDK validates and writes, NOT to write `.critique` files directly.**

Critique findings are **advisory** — categorized prose-quality suggestions on an annotation's text. They never block merge; they never modify source automatically. The whole point is opinionated feedback that the user opts into.

## Step 0 — check for an active review session (FIRST, BEFORE ANY WORK)

Run `aristo session active`. If it prints an id, run `aristo session status` for the kind and subject. Three cases:

- **Empty stdout** → no active session; proceed normally.
- **Status shows `kind: critique-review`** → there is a prior critique-review session in flight (e.g., from a previous turn that didn't reach exit). Resume it: jump to step 5 with that session id; do NOT enqueue new tasks or spawn workers, because the user has unfinished triage to handle first.
- **Status shows a different `kind` (e.g., `proof-review`)** → REFUSE. Print: "an aristo `<kind>` session is currently active (id=<id>, subject=<subject>). Exit it first with `aristo session exit` (or `aristo session exit --defer-undecided` to park open items), then re-invoke `/aristo-critique`." Stop here. Do not enqueue, spawn, or touch state.

This check is Layer 3 of the three-layer enforcement (Layer 1 is the SDK pre-check that refuses `aristo critique` while a session is active; Layer 2 is the `UserPromptSubmit` hook that reminds you every turn). The skill body discipline matters because some agents skip the SDK check by going directly to a worker subagent — the body refusal in this step is the last line of defense.

## Step 1 — check the queue

Read `aristo critique --queue-status` (`pending:` and `claimed:` counts). Resume only an in-scope queue; don't duplicate a prior dispatch or consume unrelated tasks. If not already dispatched, agree on scope and run `aristo critique --filter id=<comma-separated-ids>` (or `--filter file=<path>`). Bare `aristo critique` errors.

Recheck the counts. Each pending task embeds the focal text PLUS sibling and parent texts — no source reads needed. If there's nothing pending or claimed, report the dispatch result and stop. A claim without a live worker is a blocker, not a drained queue.

## Step 2 — continuous dispatch with looping workers (max N=4 in flight)

**Workers loop, unlike verify.** Critique tasks are shallow (annotation text only; no deep code reads); reusing context across siblings is actually *helpful* for vocabulary alignment and parent-shape findings. So workers don't need the one-shot-per-task discipline verify uses — they loop on `--pop-next` until the queue drains and return their accumulated results.

Spawn up to **N=4** background workers via `Agent(run_in_background=true, model="sonnet", ...)`. Use the **Sonnet model** — critique is shallow prose work; Opus is overkill and slower. As each worker completes (drained the queue), check `--queue-status`; if pending > 0 (a worker terminated early via a CLI error and left stragglers), spawn one replacement. Proceed to step 3 only when pending, claimed and in-flight are all zero. Report stranded ids and stop. Only after confirming the worker has stopped, offer to requeue that one id with `aristo critique --filter id=<id>` so another worker can pop and submit it. If the CLI skips it as unchanged, add `--rerun`.

```
in_flight = 0
loop:
    status = aristo critique --queue-status
    if status.pending == 0 and in_flight == 0:
        if status.claimed > 0: report stranded ids and the recovery command above, then stop
        break
    while in_flight < 4 and status.pending > 0:
        spawn Agent(run_in_background=true, model="sonnet", prompt=worker_prompt)
        in_flight += 1
        status = aristo critique --queue-status
    # wait for any worker to return; on each completion:
    #   in_flight -= 1; record the batch of results; re-check queue
```

Each worker gets **Bash tools only** — no `Write`, no `Read`. The task body is self-contained; no source reads are needed. **Workers cannot create `.critique` files directly**; the SDK is the sole writer via `aristo critique --submit-findings`.

Use a prompt structured exactly like this:

````
You are an aristo critique WORKER. Loop on `aristo critique --pop-next`
to claim queued annotation-critique tasks, decide categorized findings
from the embedded context, submit via `aristo critique --submit-findings`,
and exit when the queue drains. The task body is SELF-CONTAINED — you do
NOT need to read source files. Use Bash only for the SDK calls and result read below.

## Worker loop

while true; do
  task=$(aristo critique --pop-next) || exit 1
  if [ -z "$task" ]; then
    break        # queue drained — exit cleanly
  fi
  # parse $task (TOML), decide findings, submit
done

The task body printed by `--pop-next` has this shape:

```toml
id = "balance_no_duplicate_cells"
text = "Balance never duplicates cells across rebalance operations."
verify = "neural"
file = "src/btree.rs"                 # for reporting only; do NOT read this file
site = "fn balance_non_root (line 142)"
text_hash = "sha256:..."
body_hash = "sha256:..."

[parent]
id = "balance_invariant"
text = "The B-tree balance operation preserves the no-duplicate invariant."

[[siblings]]
id = "g3_no_cell_aliasing"
text = "Cell array slots do not alias across pages."

[[siblings]]
id = "cumulative_counts_disjoint"
text = "Cumulative cell counts are disjoint between adjacent leaves."
```

The `text` field is the FOCAL annotation you are critiquing. The
optional `parent` and `siblings` provide cross-annotation context for
parent-shape findings and vocabulary alignment.

## Your task per loop iteration

Decide whether the focal `text` has improvement opportunities along
any of these dimensions:

- **rephrasing**: prose could be clearer (double-negation, passive
  voice, ambiguous antecedent). MUST include a `suggested_text` that
  proposes a specific rewrite.
- **parent-shape**: the focal annotation overclaims/underclaims
  relative to its parent, or has a vocabulary mismatch with siblings
  in a way that breaks the parent's decomposition.
- **vocabulary**: word choice inconsistent with siblings (e.g., "cells"
  vs "records"). Suggested_text optional.
- **scope**: claim is broader or narrower than the focal site warrants.
- **clarity**: vague, weasel-worded, or hedged prose that obscures
  what's actually being claimed.

Each dimension has a severity:
- **strong-suggest**: author should act unless they have a specific reason not to.
- **suggest**: author should consider acting; not urgent.
- **info**: informational only; no action recommended.

If the focal text is fine, return ZERO findings — an empty critique
is a valid outcome and means "I looked, nothing to add."

## JSON schema (what you submit)

```json
{
  "critique": {
    "critiqued_at_text_hash": "<text_hash from task verbatim>",
    "produced_at_body_hash": "<body_hash from task verbatim>",
    "produced_by": "aristo-critique@v{{SDK_VERSION}}",
    "attempts": 1,
    "findings": [
      {
        "category": "rephrasing",
        "severity": "strong-suggest",
        "rationale": "...",
        "suggested_text": "..."
      }
    ]
  }
}
```

Do NOT include `finding_count` or `highest_severity` — the SDK derives
those on accept.

## Hard rules (validator rejects on violation)

1. `category` MUST be exactly one of: `rephrasing`, `parent-shape`, `vocabulary`, `scope`, `clarity`. No other values.
2. `severity` MUST be exactly one of: `strong-suggest`, `suggest`, `info`. No other values.
3. Every finding MUST have a non-empty `rationale`. A finding without a rationale is noise.
4. Findings with `category = "rephrasing"` MUST include a non-empty `suggested_text`. If you can't propose specific replacement text, use `category = "clarity"` instead if it fits; `info` is a severity, not a category.
5. `critiqued_at_text_hash` and `produced_at_body_hash` MUST be copied verbatim from the task body — the SDK checks they match the current index (staleness anchor).
6. Keep `attempts = 1` for the same task, including any corrections to the submission.

## Submit

```bash
aristo critique --submit-findings --id "$id" --json "$json"
```

Pass the serialized JSON as one argument. In Bash, use a quoted heredoc to populate `json`; prose can contain apostrophes.

On accept: stdout has `accepted: sha256:<hex>` — capture the hash.
On reject: stderr has structured errors. Fix and retry up to 2 more times (3 total). After the third failure, log the failure to your accumulating summary and continue to the next task.

## Return when the loop exits

When `--pop-next` returns empty, return your accumulating per-task summary. One block per task, separated by `===`:

```
accepted: <id>  sha256:<hex>  findings=<N>
---
<TOML content from .aristo/critiques/<id-with-colons-to-underscores>.critique, verbatim>
===
accepted: <id-2>  sha256:<hex>  findings=0
---
<TOML content>
===
rejected: <id-3>  <one-line summary>
---
<full stderr from final failed submit attempt>
```

For each accepted task, use `cat` via Bash to read the stamped `.aristo/critiques/<filename>.critique` (replace each `:` in the id with `__`).

If your worker drained the queue without processing anything:

```
worker exited: queue drained on entry
```
````

When the worker returns, parse each `===`-separated block. Aggregate across all workers for the final summary.

## Step 3 — call `aristo critique --apply-findings`

Run the SDK's apply step via `Bash`:

```bash
aristo critique --apply-findings
```

This re-validates `.critique` files against the current index, summarizes findings by severity and caches the critiqued text hash and finding count. Route any canon matches to `/aristo-intent-suggestions`, not a prose rewrite.

## Step 4 — summary report

Emit a short markdown summary:

```
## Critique results

| Outcome | Count |
|---|---|
| Critiqued (with findings) | N |
| Critiqued (clean — no findings) | N |
| Rejected | N |
| Total findings | N (strong-suggest: A, suggest: B, info: C) |
```

If there are findings the user might want to act on (anything that's not info), offer the interactive review in step 5. Otherwise stop with a one-line "ok: critique complete."

## Step 5 — interactive review wrapped in a review session

For findings with `severity` ≥ `suggest`, offer to walk through them. This is the **review session** flow — every decision lands as a substrate-recorded triage state and stamps `disposition` into the `.critique` file, so future `--apply-findings` runs hide reviewed findings by default.

### 5.0 Open the session

If step 0 found no active session, start one now:

```bash
aristo session start critique-review --subject "<short description of what's being reviewed>"
```

If resuming, skip the start. Track findings explicitly: `session start` need not list every finding. Before closing early, record each unvisited finding as `pending` via `aristo session decide`.

### 5.1 Opening choice

```
Question: How would you like to review the N actionable findings?
Options:
- Walk through all findings           — go through each suggestion step by step
- Strong-suggest only                 — focus on the most important findings
- Skip review (defer to backlog)      — `aristo session exit --defer-undecided` (after marking remaining findings pending)
- Abort (drop this review entirely)   — `aristo session abort` (destructive; confirmation prompt)
```

### 5.2 Per-finding action menu

For each finding rendered (in walk order), build the item ref as `<critique_id>#<finding_index>` (zero-based) and offer:

```
Question: <critique_id>#<index> [<category>, <severity>]. What next?
Options:
- Accept                              — `aristo session decide --item <ref> --bucket accepted [--note "..."]`
- Reject                              — `aristo session decide --item <ref> --bucket rejected [--note "..."]`
- Defer (park for later)              — `aristo session decide --item <ref> --bucket pending [--note "..."]`
- Apply the suggested rewrite         — for category=rephrasing only: edit source to use suggested_text, then `aristo session decide --item <ref> --bucket accepted --note "applied"`
- Stop review (defer remaining)       — `aristo session exit --defer-undecided`
```

For non-rephrasing findings (vocabulary, parent-shape, scope, clarity), the action menu skips "apply the suggested rewrite" — those usually need human judgment to act on. Just offer Accept/Reject/Defer/Stop.

On **Accept** (without applying): records the decision; the user will act on the finding manually. The SDK stamps `disposition = "accepted"` into the `.critique` file.

On **Reject**: records the decision and emits a per-kind fingerprint to `.aristo/sessions/rejections.log`. Future critique runs on the same focal annotation will route any equivalent finding (same category + similar rationale prefix) to a separate "auto-rejected" menu instead of the main flow — the user can still see them, but they don't clutter the open list.

On **Defer**: records the decision; the finding moves to the per-kind backlog (`.aristo/sessions/backlog/critique-review.toml`). Check that backlog when resuming.

On **Apply rewrite**: run `aristo lang --file <path>` and check that the source still matches the critiqued claim. Preserve syntax, id and target, including `site =` and all TS/JS `//` prefixes. Construct the diff, confirm via a second `AskUserQuestion` showing the proposed change, then apply. Call `aristo session decide --item <ref> --bucket accepted --note "applied"`. A changed text hash invalidates any old proof.

### 5.3 Closing the session

When all findings are decided OR the user picks "Stop review (defer remaining)":

- **All decided** → `aristo session exit` (strict close; succeeds because every item has a bucket).
- **Stopped early** → `aristo session exit --defer-undecided` (after marking remaining findings pending).

Print the closing summary. Offer to re-verify edited claims after the session closes. If refreshing docs with `aristo stamp --skip-canon`, wait until then too.

## What this skill does NOT do

- It does NOT write `.aristo/critiques/<id>.critique` files directly. The SDK is the sole writer via `aristo critique --submit-findings`.
- It does NOT edit `.aristo/index.toml` directly. The SDK manages that cache.
- It does NOT auto-apply suggested rewrites. Every source edit requires explicit user confirmation via a second `AskUserQuestion`.
- It does NOT default to all annotations. Require an explicit scope (`--filter` or `--staged`); only sweep everything on request.

## Anti-patterns

- ❌ Granting `Read` or `Write` to a spawned worker. Critique workers are Bash-only; the task body is self-contained and exploration would just burn tokens.
- ❌ Spawning Opus workers. Use Sonnet — critique is shallow prose work, Opus is overkill.
- ❌ Verify-style one-shot workers for critique. Critique tasks are shallow; the per-spawn overhead exceeds the per-task work. Loop until drained.
- ❌ Using `category = "rephrasing"` without a `suggested_text`. The validator rejects this — use `clarity` only if the finding fits.
- ❌ Returning more than 3-4 findings per annotation. If the annotation needs that much critique, it probably needs a rewrite or split, not a long list of nits.
- ❌ Submitting findings of severity `info` only. They surface as low-priority noise; if you have nothing actionable to say, return an empty critique (zero findings is a valid result).
- ❌ **Editing source without explicit confirmation.** Every source edit (when applying a rewrite suggestion) requires a second `AskUserQuestion` showing the diff before it lands.
- ❌ Skipping step 0's `aristo session active` check. Layer-3 enforcement exists because some agents jump straight to the worker subagent and bypass the SDK pre-check. The skill body is your last line of defense — always run the check first.
- ❌ Starting a critique-review session and walking away without `exit` / `exit --defer-undecided` / `abort`. An open session blocks stamp and verification. Always reach a close path.
- ❌ Walking findings interactively without wrapping in a session. Decisions made outside a session aren't recorded — the `.critique` file keeps no disposition, future `--apply-findings` re-surfaces everything, and there's no rejection log for the auto-rejection filter to consult next time.
