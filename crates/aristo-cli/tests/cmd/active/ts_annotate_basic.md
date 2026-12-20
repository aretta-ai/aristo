# `aristo stamp --check` — TypeScript and TSX annotations in sync

Source: TypeScript front-end contract (v1), §§1–5, 7.

The same source walk finds a function in `limit.ts` and an arrow component
in `Label.tsx`. The fixture index pins the body boundaries: the function's
block includes its braces, while the JSX expression excludes the semicolon.
The read-only check must match both entries.

```console
$ aristo stamp --check
→ Walking source from [..] …
→ Found 2 annotations
→ Checking for parent-link cycles
  status (from .aristo/proofs/): fresh: 0, stale: 0, refuted: 0, unverified: 2

ok: index is up to date (no rewrite needed).

```
