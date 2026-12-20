# `aristo stamp --check` — reject an unclosed continuation

Source: TypeScript front-end contract (v1), §§2–3.

The arguments run onto a second comment line. Report the start of the
directive, not the last continuation or the declaration that interrupts it.
The companion `ts_directive_errors_malformed` and `ts_directive_errors_detached`
fixtures each isolate one more failure: the source walk stops at the first error.

```console
$ aristo stamp --check
? 1
→ Walking source from [..] …
error: walk failed: failed to parse [..]/unclosed.ts: source did not parse as TypeScript/JavaScript: line 2: unclosed @aristo intent argument list

```
