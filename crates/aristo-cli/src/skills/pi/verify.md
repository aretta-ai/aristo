# Aristo verification in Pi

## Lead: agree the scope before dispatch

Ask **Changed · neural / Everything · neural / Filter / Full / Both**.
Confirm requested ids and mode. Audit first (`aristo verify --audit --strict`)
and inspect stale and unknown counts. Refresh a missing or stale index only
with write permission via `aristo stamp --skip-canon` outside review.
Keep source and cited ids stable from dispatch through apply.

- Local: check `aristo verify --queue-status` first. For new work use
  `aristo verify --filter id=<comma-separated-neural-ids>`, adding `--rerun`
  only to include already-clean claims. Don't run unfiltered mixed dispatch.
  Count pending and claimed even after errors; don't redispatch claimed ids.
- Server: only with explicit authorization, supported canon coverage and
  sign-in, select full ids separately. Use `aristo auth status`; offer
  `aristo auth login --server https://<org>.aretta.ai` if needed. Follow
  the session via `aristo verify --view <session-id>`. Report summary-only
  results as such; never manufacture per-claim evidence. Both means both
  authorized arms, not a fallback to another without asking.

At most **5 one-shot workers**. Each gets one claim and uses `bash` and
`read` only. Give it these worker instructions, not a copy of the index.

{{## Step 1 — claim|## Submit the verdict}}

## Worker: submit once, then return

Use `aristo verify --submit-verdict --id "$id" --json "$json"`. Successful
submission already writes `.aristo/proofs/<id>.proof` **before review**.
Return the digest or report the stranded claim after the retry limit.
Do not pop a second task.

## Lead: apply and review

After verifying the reports and checking the queue is drained, run
`aristo verify --apply-verdicts` once, then `aristo verify --audit --strict`.
Check expected ids and unknown counts separately. Report failures honestly.
Start `aristo session start proof-review --subject "<scope>"` only for
authorized interactive review; resume the same review if already active.

{{### 3.1 Tally|### 3.2}}

Render the card first, in chat, **subject-only**. Then ask one question.

- **✗ Refuted**: show id, file, site, claim, tested path and concrete
  violation. Offer Fix / Waive / Re-run / Defer. Obtain a reason separately
  for an eligible waiver (`aristo verify --accept <id> --because "<reason>"`).
  Defer guarded operations and reruns until the session is closed.
- **✓ Verified**: show id, site, claim and concise conclusion. Offer
  Mark reviewed / View proof / Defer. For View show the stamped steps,
  grounds, line ranges and reasons, then ask again.
- **Inconclusive**: show the gap. Number all suggestions. Give each its own
  question and `<id>#<suggestion_index>`; don't infer sibling decisions.

For every fix or addition, check `aristo lang --file <path>`, show the
exact diff and obtain a second confirmation before editing. Record actual
decisions via `aristo session decide --item <id>#verdict --bucket <accepted|rejected|pending>`
or the zero-based suggestion ref. Review never authorizes a commit.

{{### 3.3 Closing|## What this skill}}
