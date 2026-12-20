# Aristo prose critique in Pi

Lead: check `aristo critique --queue-status` before dispatch. For fresh
work, run `aristo critique --filter id=<comma-separated-ids>` **before**
opening review. Never use bare critique or re-enqueue existing claims.
Run at most **4 looping workers**. Brief them to use `bash` only for the
following SDK commands. Each task is self-contained: no source reads,
no direct writes. Stop on a pop error; do not treat it as a drained queue.

{{## Worker loop|## Submit}}

## Worker: submit each task before popping another

Use `aristo critique --submit-findings --id "$id" --json "$json"`.
Report every id, findings count and digest, including clean outcomes.

## Lead: apply and review

Check exact `.aristo/critiques/<id>.critique` bytes against reports.
After the queue drains, `aristo critique --apply-findings` validates
and caches critique metadata. Summarize clean, rejected and actionable
results. Offer an interactive review for the latter.

{{### 5.0 Open|### 5.2}}

Show each finding's id, zero-based index, category, severity, text and rationale before
asking **Accept / Reject / Defer / Apply rewrite / Stop**. Offer Apply only
for rephrasing: read current text, check `aristo lang --file <path>`, show
the diff in chat and obtain a second confirmation before editing.
Then `aristo session decide --item <critique_id>#<finding_index> --bucket <accepted|rejected|pending>`,
adding `--note "applied"` only for a successful edit. Acceptance by itself
is not permission to rewrite.

{{### 5.3 Closing|## What this skill}}
