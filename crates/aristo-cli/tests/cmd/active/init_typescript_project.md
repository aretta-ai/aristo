# `aristo init` — seed TypeScript build-output exclusions

Source: TypeScript front-end contract (v1), §9.

This package has a `tsconfig.json` but no `Cargo.toml`. Announce the five
globs written to `aristo.toml` without telling the developer to install
Rust macros. The output fixture checks the saved configuration.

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
