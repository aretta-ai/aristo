# Aristo canon suggestions

{{## Two channels|## Step 0}}

## Select a mode

Ask which scope to review. Status is `aristo canon suggestions --counts`
only: no session or writes. Backlog skips matching. Otherwise, with
permission for server matching and no open review, run
`aristo stamp --refresh-canon`. Offer matches only (A), suggestions only
(B), or both, scoped by file or objective where supported. Report counts
and stop if empty. Start `aristo session start intent-review --subject "<scope>"`
unless resuming. Show new vs pending counts alongside numbered choices.

## A. Primary matches

Read `aristo canon list`. Show each id, site, tier and confidence with
**Your text:** and **Match (NEW):** in chat. Explain the binding and any
verification level change. Ask **Accept rewrite and bind / Reject / Skip**.
Use `aristo session decide --item match:<annotation-id>#<canon-id> --bucket <bucket>`
(accepted, rejected, pending). Acceptance invokes a source rewrite; confirm
it separately first. Check language and installed CLI support, particularly
for TS/JS and C directives. Never accept an unsupported rewrite.

## B. Related invariants

Read `aristo canon suggestions` then `aristo canon suggestions <objective>`.
Decide parent-first, once per cluster. Show asserted and missing members.
Ask **Explore / Reject cluster / Skip**. Rejecting discards dragged-in
siblings only; keep independent matches and the seeding primary.
Record the decision on `cluster:<key>`. For an explored cluster:

1. Show each sibling, then ask **Adopt / Reject / Skip** individually.
2. For each adoption, locate the enforcement site from `applies_to`,
   canonical text and description. Include the objective if missing.
3. Show the site signature, surrounding source and a pure additive snippet
   using `aristo lang --file <path>`. Ask **Confirm / Different site / Skip**
   per write. Record each decision on `sibling:<key>#<canon-id>`. Distinguish
   approved plans from successful writes.

Keep blocked adoptions pending. After explicit close, recheck source, scope
and consent. Only then write confirmed additions, refresh matching via
`aristo stamp --refresh-canon` and verify the actual match before any
`aristo canon accept <annotation-id> <canon-id>`. Don't run stamp inside
intent-review or repeat a rewrite already performed by the session.
