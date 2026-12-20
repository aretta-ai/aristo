# Workflow: `aristo init` → `aristo stamp` — skip dependencies and generated code

Source: TypeScript front-end contract (v1), §§7, 9.

Here `package.json` and source files identify the project without a
`tsconfig.json`. The walker skips `node_modules/` by default. The seeded
excludes must also work at the root (`dist/generated.ts`) and under a
package (`packages/web/.next/`). Only the two authored claims belong in
the index.

```console
$ aristo init
ok: created aristo.toml
ok: seeded [index] exclude for TypeScript build output: **/dist/**, **/build/**, **/out/**, **/.next/**, **/coverage/**
ok: created .aristo/index.toml (local cache; gitignored)
ok: added `.aristo/index.toml` to .gitignore
ok: added `.aristo/catalogue.json` to .gitignore
ok: added `.aristo/sessions/` to .gitignore
ok: added `.aristo/nudge-state.toml` to .gitignore
ok: added `.aristo/verify-queue/` to .gitignore
ok: added `.aristo/critique-queue/` to .gitignore
ok: added `.aristo/critiques/` to .gitignore
ok: added `.aristo/proofs/*.proof.bak` to .gitignore
ok: added `.aristo/archive/` to .gitignore
ok: created .aristo/specs/
ok: created .aristo/doc/

```

```console
$ aristo stamp --skip-canon
→ Walking source from [..] …
→ Found 2 annotations
→ Checking for parent-link cycles
  status (from .aristo/proofs/): fresh: 0, stale: 0, refuted: 0, unverified: 2
→ Rendered doc artifacts to .aristo/doc/ (2 written, 0 unchanged)
→ canon-match: skipped (`--skip-canon`).

ok: stamped 2 annotations into .aristo/index.toml

$ aristo list
  clamp_count           intent  verify=neural  status=unknown
  trim_name             intent  verify=neural  status=unknown

2 annotations  (2 intent / 0 assume)

```
