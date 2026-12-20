# Workflow: verify a TypeScript claim through the neural queue

Source: TypeScript front-end contract (v1), §§4–5, 7; `docs/decisions/index-as-local-cache.md`.

Start with an unverified local index. A worker claims the task, cites the
TypeScript function at lines 2–4 and submits a verdict with the two hashes
from the queue. The SDK computes the code ground's hash; the output fixture
checks the written proof. Live reads see the verdict as soon as the SDK
accepts it. Applying it revalidates the proof and updates the cached status.

## Enqueue and claim

```console
$ aristo stamp --skip-canon
→ Walking source from [..] …
→ Found 1 annotations
→ Checking for parent-link cycles
  status (from .aristo/proofs/): fresh: 0, stale: 0, refuted: 0, unverified: 1
→ Rendered doc artifacts to .aristo/doc/ (1 written, 0 unchanged)
→ canon-match: skipped (`--skip-canon`).

ok: stamped 1 annotation into .aristo/index.toml

$ aristo verify
ok: 0 annotations verified, 0 skipped (documentation-only).
→ 1 entry pending neural verification — enqueued under .aristo/verify-queue/pending/.
  In Claude Code (or another agent with the aristo-verify skill installed), run:
    /aristo-verify
  to produce verdicts for each pending entry. The skill writes .aristo/proofs/<id>.proof
  files; run `aristo verify --apply-verdicts` to validate and apply them to the index.

$ aristo verify --pop-next
id = "is_positive"
text = "Only positive values pass."
file = "src/check.ts"
site = "fn isPositive (line 1)"
text_hash = "sha256:a667d201b2290b8bd24e6e7724fbc5810f687829dfd16e3f97a84ba045520f77"
body_hash = "sha256:e2df1e0ea35a145f2ab1441ed5f23b76d1fdca883bddb69eef83a16022bbfd4d"

```

## Submit, apply and audit offline

```console
$ aristo list
  is_positive           intent  verify=neural  status=unknown

1 annotations  (1 intent / 0 assume)

$ aristo verify --submit-verdict --id is_positive --json '{"verdict":{"type":"verified","method":"neural","produced_at_text_hash":"sha256:a667d201b2290b8bd24e6e7724fbc5810f687829dfd16e3f97a84ba045520f77","produced_at_body_hash":"sha256:e2df1e0ea35a145f2ab1441ed5f23b76d1fdca883bddb69eef83a16022bbfd4d","produced_by":"fixture@1","attempts":1,"property_kind":"invariant"},"verified":{"proof":{"conclusion":"Only positive values pass.","steps":[{"path":"0","claim":"The only return tests strict positivity.","relation_to_parent":"decomposes","grounds":[{"kind":"code","file":"src/check.ts","lines":"2-4","reason":"The predicate returns value > 0."}]}]}}}'
accepted: sha256:e7442b3b1e3f58c242949ae8b75d342deb9b0da1a3d549b73f6f15d5192a74a0

$ aristo list
  is_positive           intent  verify=neural  status=neural

1 annotations  (1 intent / 0 assume)

$ aristo verify --apply-verdicts
applied: 1/1 verdict(s) (0 rejected, 0 unparseable).

$ aristo list
  is_positive           intent  verify=neural  status=neural

1 annotations  (1 intent / 0 assume)

$ aristo verify --audit --strict
→ Audited 1 annotation(s) from source + .aristo/proofs/
  fresh: 1, unknown (unverified): 0, stale: 0, refuted: 0, orphan proofs: 0

ok: all verification-bearing annotations are fresh.

```
