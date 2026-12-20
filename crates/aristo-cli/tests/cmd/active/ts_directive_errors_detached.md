# `aristo stamp --check` — reject a detached directive

Source: TypeScript front-end contract (v1), §§2–3.

A blank line prevents adjacency. Neither assigning the claim to a distant
function nor silently omitting it is safe.

```console
$ aristo stamp --check
? 1
→ Walking source from [..] …
error: walk failed: failed to parse [..]/detached.ts: source did not parse as TypeScript/JavaScript: line 1: detached @aristo intent directive (blank line before target)

```
