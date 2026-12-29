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
    ],
    "line": 1,
    "covered_region": "function",
    "text": "The C boundary uses the same limit.",
    "text_hash": "sha256:f03a3a7b10f5429b4dd49ae74641c532f5b189ce432aa908edac89499f609165",
    "body_hash": "sha256:39cda4d570d285c7614d0b70d0bb5bfafd4ad3aefd83c9d913ec98ccda897235"
  },
  {
    "id": "rust_length",
    "kind": "intent",
    "verify": "neural",
    "status": "unknown",
    "file": "src/lib.rs",
    "site": "fn valid_length (line 1)",
    "line": 1,
    "covered_region": "function",
    "text": "Lengths above 255 are rejected.",
    "text_hash": "sha256:2076a43a7f14699abbb4852a670b3be448268c1740bb2f3c38e29bbb10193c70",
    "body_hash": "sha256:6a9f2e99327f7b37e91c1a42eb3180ceb1800ab709fa8b2752847ce12b3b8eed"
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
    ],
    "line": 1,
    "covered_region": "function",
    "text": "The binding rejects overlong inputs.",
    "text_hash": "sha256:94b69eb51ac456bae939835e8b9cb434f0a3b03bc020b22a152d17c0d6f9db21",
    "body_hash": "sha256:c9e627b13bdb2ce8996b7a5713d03949301034bdec658a4492b6123a9cb510e8"
  }
]

```
