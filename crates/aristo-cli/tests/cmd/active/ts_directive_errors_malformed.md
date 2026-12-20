# `aristo stamp --check` — reject a malformed argument

Source: TypeScript front-end contract (v1), §§2–3.

Balanced parentheses do not make a valid directive. Name the misspelled
keyword instead of silently dropping the claim or using the default verifier.

```console
$ aristo stamp --check
? 1
→ Walking source from [..] …
error: walk failed: failed to parse [..]/malformed.ts: source did not parse as TypeScript/JavaScript: line 3: unknown annotation argument `verfiy`

```
