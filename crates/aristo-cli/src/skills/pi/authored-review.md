{{# Aristo authored-intent review|## Step 0}}

Run `aristo review --json`. If `baseline_captured` is true, show `new_count`
and `backlog_count` from the extension's edit window. Otherwise report only
`unreviewed_count`. Stop if zero. Ask **Critique-first / Review now / Not now**.

- **Critique-first**: inspect the queue, then enqueue only missing work with
  `aristo critique --filter id=<comma-separated-unreviewed-ids>` **before**
  opening any review session. Follow `/skill:aristo-critique`; don't enqueue
  twice or treat completed critique as approval.
- **Review now**: number the items. Show each actual claim, id, file, site
  and status before asking **Mark reviewed / Edit / Delete / Skip**. Use
  `aristo review --mark <id>` only for that approved version. Show edits
  or deletions as diffs; confirm separately before writing. Validate syntax
  with `aristo lang --file <path>`; after approved changes refresh outside
  review via `aristo stamp --skip-canon`. Re-review changed claims.
- **Not now**: leave the backlog intact.

Re-read `aristo review --json` to report what's left.
