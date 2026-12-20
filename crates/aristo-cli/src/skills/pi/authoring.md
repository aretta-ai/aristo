{{# Aristo annotation authoring|### Accepting a canon match}}

### Review canon matches individually

Show the actual match and site via `/skill:aristo-intent-suggestions`.
`aristo canon accept` rewrites source and binds a proof obligation. Ask
for each rewrite; don't infer authorization from project conventions or
accept another annotation as a side effect. Leave unsupported sites pending.

{{## The shape of a good intent|### Mechanism}}

### Propose changes from this session only

Read `git diff HEAD` and inspect new files in scope. Check existing intents
at each changed site. Re-evaluate a body-drifted claim against current code;
fix it or route to `/skill:aristo-verify` rather than silently blessing it.
Apply the content gate strictly to uncovered sites. Show the site, text and
a concise public rationale, then ask for each proposed edit separately.
Validate approved changes with `aristo lint --check`. Refresh with
`aristo stamp --skip-canon` only with permission and outside review.

{{### Why diff mode|## Canonical principles}}

## Canonical principles

{{## What an intent is FOR|}}
