# `aristo lang --file <path>` — TSX and JavaScript in a Rust repo

Cheat-sheet text approved by the lead on 2026-12-20 (long form, parity with Rust/C)

Source: TypeScript front-end contract (v1), §§1, 9.

The file extension wins over the repository manifest. A TSX component
and a JavaScript ES module use the same directive syntax, not Rust
attributes. Each answer names the file that selected the language.

```console
$ aristo lang --file app.tsx
Detected language: TypeScript (from app.tsx)

# Aristo annotation syntax — TypeScript

## Directive form (a `//` line comment directly above the item)
  // @aristo intent("A minute is 60 seconds.", verify = "neural", id = "minute_s", parent = "hour_s")
  export function minute() { return 60; }

## Continuation (keep writing `//` lines until the closing parenthesis)
  // @aristo intent("An hour is 3600 seconds.",
  //   verify = "neural", id = "hour_s")
  const hour = () => 60 * minute();

## Assume (no verify field; states external invariants you rely on)
  // @aristo assume("The system clock is accurate.")
  function nowMs() { return Date.now(); }

## Explicit target (site = "name" as the FIRST argument)
  // @aristo intent(site = "nowSeconds", "Rounds down to whole seconds.", verify = "neural")

  function nowSeconds() { return Math.floor(Date.now() / 1000); }
Use the name alone or a qualified member name such as "Store.read", without "fn".
File and module declarations take priority over locals. Ambiguous names are errors.

## Targets (TypeScript and JavaScript)
  function, arrow or function-valued binding  fn NAME
  anonymous default function export          fn default
  method, accessor, constructor              fn CLASS.MEMBER
  field set to an arrow or function          fn CLASS.MEMBER
  const object method or arrow property      fn NAME.KEY
  class, interface, type alias, enum          class / interface / type / enum NAME
  other class field, enum member             field NAME.MEMBER
  namespace or module with a body            mod NAME
  other const, let or var                    const NAME
  statement inside a function                enclosing function site
  other top-level statement or export list   stmt

## Parent linkage (singular or list)
  parent = "balance_no_duplicate_cells"
  parent = ["a", "b"]

## Verify levels
  false      | documentation only; no check ever runs
  "neural"   | AI-reasoned property check
  "test"     | test-based verification (not yet implemented)
  "full"     | server formal proof attempt (canon-bound claims only)
  true       | resolves to project default in aristo.toml [verify] default_method

## Notes
  No runtime package needed: directives are comments.
  Use standalone `//` lines, not block comments or JSDoc.
  Comments and decorators can intervene. A blank line breaks attachment
  unless `site` names a target elsewhere in the same file.

```

```console
$ aristo lang --file script.mjs
Detected language: TypeScript (from script.mjs)

# Aristo annotation syntax — TypeScript

## Directive form (a `//` line comment directly above the item)
  // @aristo intent("A minute is 60 seconds.", verify = "neural", id = "minute_s", parent = "hour_s")
  export function minute() { return 60; }

## Continuation (keep writing `//` lines until the closing parenthesis)
  // @aristo intent("An hour is 3600 seconds.",
  //   verify = "neural", id = "hour_s")
  const hour = () => 60 * minute();

## Assume (no verify field; states external invariants you rely on)
  // @aristo assume("The system clock is accurate.")
  function nowMs() { return Date.now(); }

## Explicit target (site = "name" as the FIRST argument)
  // @aristo intent(site = "nowSeconds", "Rounds down to whole seconds.", verify = "neural")

  function nowSeconds() { return Math.floor(Date.now() / 1000); }
Use the name alone or a qualified member name such as "Store.read", without "fn".
File and module declarations take priority over locals. Ambiguous names are errors.

## Targets (TypeScript and JavaScript)
  function, arrow or function-valued binding  fn NAME
  anonymous default function export          fn default
  method, accessor, constructor              fn CLASS.MEMBER
  field set to an arrow or function          fn CLASS.MEMBER
  const object method or arrow property      fn NAME.KEY
  class, interface, type alias, enum          class / interface / type / enum NAME
  other class field, enum member             field NAME.MEMBER
  namespace or module with a body            mod NAME
  other const, let or var                    const NAME
  statement inside a function                enclosing function site
  other top-level statement or export list   stmt

## Parent linkage (singular or list)
  parent = "balance_no_duplicate_cells"
  parent = ["a", "b"]

## Verify levels
  false      | documentation only; no check ever runs
  "neural"   | AI-reasoned property check
  "test"     | test-based verification (not yet implemented)
  "full"     | server formal proof attempt (canon-bound claims only)
  true       | resolves to project default in aristo.toml [verify] default_method

## Notes
  No runtime package needed: directives are comments.
  Use standalone `//` lines, not block comments or JSDoc.
  Comments and decorators can intervene. A blank line breaks attachment
  unless `site` names a target elsewhere in the same file.

```
