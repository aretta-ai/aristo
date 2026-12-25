# `aristo list --json` — one inventory for Rust, C and TypeScript

Source: TypeScript front-end contract (v1), §§2, 7, 10.

The C wrapper and the TypeScript binding both cite the Rust invariant.
A fresh checkout has no local index. Listing it must recover all three
claims in id order, with their files, sites and cross-language links.
The explicit TypeScript target is `valid`, not the adjacent `MAX`.

```console
$ aristo list --json
[
  {
    "id": "c_length",
    "kind": "intent",
    "verify": "neural",
    "status": "unknown",
    "file": "ffi.c",
    "site": "fn valid_length (line 1)",
    "parent": [
      "rust_length"
    ]
  },
  {
    "id": "rust_length",
    "kind": "intent",
    "verify": "neural",
    "status": "unknown",
    "file": "src/lib.rs",
    "site": "fn valid_length (line 1)"
  },
  {
    "id": "ts_length",
    "kind": "intent",
    "verify": "neural",
    "status": "unknown",
    "file": "index.ts",
    "site": "fn valid (line 1)",
    "parent": [
      "rust_length"
    ]
  }
]

```
