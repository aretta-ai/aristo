# `aristo list` and `aristo show` — TypeScript sites and covered regions

Source: TypeScript front-end contract (v1), §§3–5.

With no cached index, the inventory and every lookup come from
`counter.ts`. Item selectors use the site label; file:line selectors use
the line of the directive, not the line of its target.

## Inventory in id order

```console
$ aristo list
  bounded_step          intent  verify=neural  status=unknown
  directions            intent  verify=neural  status=unknown
  freeze_directions     intent  verify=neural  status=unknown
  initial_count         intent  verify=neural  status=unknown
  new_count             intent  verify=neural  status=unknown
  nonnegative_count     intent  verify=neural  status=unknown
  overwrite_count       intent  verify=neural  status=unknown
  positive_identity     intent  verify=neural  status=unknown
  readonly_view         intent  verify=neural  status=unknown
  reset_value           intent  verify=neural  status=unknown
  unit_step             intent  verify=neural  status=unknown
  up_step               intent  verify=neural  status=unknown

12 annotations  (12 intent / 0 assume)

```

## Types, members and bindings

```console
$ aristo show 'interface View'
readonly_view (intent)
  status:    unknown
  verify:    neural
  file:      counter.ts
  site:      interface View (line 1)
  covered_region: type
  text_hash: sha256:[..]
  body_hash: sha256:[..]

  Text:
    Readers cannot assign a new count.

$ aristo show 'type Step'
unit_step (intent)
  status:    unknown
  verify:    neural
  file:      counter.ts
  site:      type Step (line 4)
  covered_region: type
  text_hash: sha256:[..]
  body_hash: sha256:[..]

  Text:
    Each step changes the count by one.

$ aristo show 'enum Direction'
directions (intent)
  status:    unknown
  verify:    neural
  file:      counter.ts
  site:      enum Direction (line 7)
  covered_region: type
  text_hash: sha256:[..]
  body_hash: sha256:[..]

  Text:
    Both directions have a signed step.

$ aristo show 'field Direction.Up'
up_step (intent)
  status:    unknown
  verify:    neural
  file:      counter.ts
  site:      field Direction.Up (line 9)
  covered_region: field
  text_hash: sha256:[..]
  body_hash: sha256:[..]

  Text:
    Up increases the count.

$ aristo show 'mod Defaults'
initial_count (intent)
  status:    unknown
  verify:    neural
  file:      counter.ts
  site:      mod Defaults (line 14)
  covered_region: module_inline_body
  text_hash: sha256:[..]
  body_hash: sha256:[..]

  Text:
    The initial count is zero.

$ aristo show 'const RESET'
reset_value (intent)
  status:    unknown
  verify:    neural
  file:      counter.ts
  site:      const RESET (line 17)
  covered_region: statement
  text_hash: sha256:[..]
  body_hash: sha256:[..]

  Text:
    Resets use the initial count.

$ aristo show 'class Counter'
nonnegative_count (intent)
  status:    unknown
  verify:    neural
  file:      counter.ts
  site:      class Counter (line 20)
  covered_region: type
  text_hash: sha256:[..]
  body_hash: sha256:[..]

  Text:
    The count stays nonnegative.

$ aristo show 'field Counter.value'
new_count (intent)
  status:    unknown
  verify:    neural
  file:      counter.ts
  site:      field Counter.value (line 22)
  covered_region: field
  text_hash: sha256:[..]
  body_hash: sha256:[..]

  Text:
    New counters start at the reset value.

```

## A qualified method and a free function

```console
$ aristo show 'fn Counter.move'
bounded_step (intent)
  status:    unknown
  verify:    neural
  file:      counter.ts
  site:      fn Counter.move (line 25)
  covered_region: function
  text_hash: sha256:[..]
  body_hash: sha256:[..]

  Text:
    A step cannot take the count below zero.

$ aristo show fn clamp
positive_identity (intent)
  status:    unknown
  verify:    neural
  file:      counter.ts
  site:      fn clamp (line 29)
  covered_region: function
  text_hash: sha256:[..]
  body_hash: sha256:[..]

  Text:
    Clamping preserves positive counts.

```

## Inside a function the statement inherits its site; at top level it uses `stmt`

```console
$ aristo show counter.ts:33
overwrite_count (intent)
  status:    unknown
  verify:    neural
  file:      counter.ts
  site:      fn reset (line 33)
  covered_region: statement
  text_hash: sha256:[..]
  body_hash: sha256:[..]

  Text:
    Reset overwrites the previous count.

$ aristo show counter.ts:37
freeze_directions (intent)
  status:    unknown
  verify:    neural
  file:      counter.ts
  site:      stmt (line 37)
  covered_region: statement
  text_hash: sha256:[..]
  body_hash: sha256:[..]

  Text:
    Direction values cannot be reassigned at runtime.

```
