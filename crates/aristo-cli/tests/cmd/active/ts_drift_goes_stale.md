# Workflow: a TypeScript body edit makes the committed proof stale

Source: TypeScript front-end contract (v1), §§4–5, 7; `docs/decisions/index-as-local-cache.md`.

The proof covers `{ return value > 0; }`. The developer has changed only
`>` to `>=` in `src/check.ts`. There is no line citation to go stale:
the changed function body alone must invalidate the verdict. Stamping
refreshes the cache but must not overwrite the proof.

## The refreshed inventory and project summary agree

```console
$ aristo stamp --skip-canon
→ Walking source from [..] …
→ Found 1 annotations
→ Checking for parent-link cycles
  status (from .aristo/proofs/): fresh: 0, stale: 1, refuted: 0, unverified: 0
→ Rendered doc artifacts to .aristo/doc/ (1 written, 0 unchanged)
→ canon-match: skipped (`--skip-canon`).

ok: stamped 1 annotation into .aristo/index.toml

$ aristo list
  is_positive           intent  verify=neural  status=stale  WARN

1 annotations  (1 intent / 0 assume)

$ aristo status

Aristo SDK v[..]
  Default verify:    "neural"

Annotations:
  Total:             1
  By kind:           intent=1   assume=0
  By verify level:   neural=1   test=0   full=0   true=0   false=0
  By status:         stale=1

Verification rate (verified / total per pipeline):
  neural:            0 / 1 (0.0%)
  test:              0 / 0 (n/a)
  full:              0 / 0 (n/a)

Tier:
  Score:             0.050  (visible)
  Tier:              Aspirant

Index health:
  schema_version: 1 (current)

Canon binding:
  Auth:              not signed in
  Answered by:       — (no canon match recorded yet)
  This checkout:     [..]
  Last fetched:      never
  Catalog version:   —
  Pending:           0
  Accepted (bound):  0
  Rejected:          0

For per-annotation diagnostics, run `aristo stamp` (or `aristo list --filter status=<state>`).

```

## CI names the stale claim and fails

```console
$ aristo verify --audit --strict
? 1
→ Audited 1 annotation(s) from source + .aristo/proofs/
  fresh: 0, unknown (unverified): 0, stale: 1, refuted: 0, orphan proofs: 0
  • stale: is_positive — code drifted since verification; re-verify
error: 1 freshness problem(s): 1 stale. Re-verify the drifted entries.

```
