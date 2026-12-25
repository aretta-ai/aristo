# TypeScript differential oracle

Checks Aristo's TypeScript and JavaScript extraction against an independent reference: the TypeScript compiler's syntax tree, not tree-sitter. The harness never runs or installs corpus code.

1. `enumerate.mjs` lists every claim target the compiler finds: declarations, members, overload groups, bound arrows and statements inside function bodies.
2. `inject.mjs` writes a copy of each corpus with a `// @aristo intent(…)` directive at every declaration target and one seeded statement per function body. Some directives use an explicit `site = "name"` selector. It also plants decoys that must not bind: directive text in strings, templates, block comments and JSX text. The mutated file is reparsed to make sure the injection didn't change any target.
3. `cli.mjs` runs a cold `aristo stamp --skip-canon` on the copy and reads both `aristo list --json` and the index. `compare.mjs` then requires an exact match for every directive: file, site, line, covered byte range, body hash and text hash. Nothing is matched approximately.
4. `drift.mjs` samples up to 12 claims per corpus and checks that a one-byte body edit changes the body hash, while an edit to another function, a blank line above the directive or a rewrapped claim doesn't.
5. `report.mjs` writes `report.md`, `score.json` and one Markdown file per failure with the expected and actual rows.

A file Aristo rejects stays red. The runner isolates it in a scratch workspace so one parse error can't hide the rest of the corpus, and it counts every blocked directive as a failure.

## Run

Needs Node 22 or later, npm, Git and Bun (used only to parse the generated `.aristo/index.toml`). Peak memory comes from `/usr/bin/time`.

```sh
cd scripts/ts-oracle
npm ci                           # TypeScript 5.9.3, pinned in package-lock.json
node --test oracle.test.mjs      # harness unit tests
node golden.mjs                  # compiler targets vs the ts_corpus golden fixtures
node fetch-corpora.mjs           # public corpora at pinned commits and versions
(cd ../.. && cargo build --release -p aristo-cli)
./run.sh --corpus zod --corpus type-fest --corpus class-validator --corpus pi --seed 1
./run.sh --quick --corpus zod --seed 1   # up to 10 files per corpus, for a smoke test
```

`run.sh` prints the score directory first and exits 0 only if every directive matched, no decoy bound, nothing crashed and every drift check passed. Set `ARISTO_BIN` to test another binary; the score records its SHA-256 and the run aborts if it changes mid-run. A full run of the four public corpora takes about a minute and 500 MiB of scratch space.

Corpora go to `target/ts-oracle/corpora/` and scores to `target/ts-oracle/scores/<UTC timestamp>/`. Set `ARISTO_ORACLE_DIR` to use another directory. `corpora.json` pins the public corpora. To add your own, name them in `corpora.local.json`, which Git ignores (`{"corpora": {"my-app": {}}}`), and copy one from a local checkout with `node fetch-corpora.mjs my-app=/path/to/my-app`. Scores contain the instrumented sources, so keep private ones private.

To inspect a run:

- `node audit.mjs <score dir>` re-hashes a seeded sample of rows with `shasum` and prints them for a manual boundary check.
- `node isolate.mjs <score dir>` replays the first rejected target in each failure cluster on the original file with a single directive, to tell a real unsupported construct from an interaction between injected directives.

## Results

On 2026-12-20, seed 1, TypeScript 5.9.3, with the extractor in this pull request stack:

| Corpus | Source | Directives | Exact |
| --- | --- | ---: | ---: |
| zod | colinhacks/zod `a68a1ae` | 16,986 | 16,986 |
| type-fest | sindresorhus/type-fest `3e07917` | 50,126 | 50,126 |
| class-validator | typestack/class-validator `2e1a5c2` | 3,615 | 3,615 |
| pi | @earendil-works/pi-coding-agent 1.10.0 `dist/` | 65,076 | 65,076 |
| Five internal TypeScript projects | internal | 104,639 | 104,639 |
| **Total** | | **240,442** | **240,442** |

No decoy bound, no file was rejected and every drift check passed. tree-sitter alone matched 216,446 of 240,442. The other 23,996 directives overlap syntax that tree-sitter-typescript 0.23 reports as an error, such as import types and variance annotations; those take the validated Oxc fallback described in `docs/decisions/typescript-frontend.md`.

The four public corpora reproduce from a clean checkout with the commands above.

## Boundaries

- The oracle is a syntax check. It doesn't type-check and can't tell whether a claim is true.
- Injected claims all use `verify = false`; verification is out of scope.
- Object-literal methods get declaration sites only on `const`-bound literals, matching the v1 contract. Accessors and properties of `let` or `var` literals are reached only through statements.
- Quick mode samples up to 10 files per corpus, stratified by extension, and is not comparable with a full run.
