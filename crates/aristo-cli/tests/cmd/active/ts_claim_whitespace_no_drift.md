# `aristo verify --audit --strict` — rewrapping a claim keeps its proof fresh

Source: TypeScript front-end contract (v1), §§2, 5.

This is the same proof as in `ts_drift_goes_stale`. This time the body
is unchanged. The author wrapped “Only positive values pass.” across
comment lines and added whitespace between words. The text hash must
still match, with the site on the first directive line.

```console
$ aristo list
  is_positive           intent  verify=neural  status=neural

1 annotations  (1 intent / 0 assume)

$ aristo show src/check.ts:1
is_positive (intent)
  status:    neural
  verify:    neural
  file:      src/check.ts
  site:      fn isPositive (line 1)
  covered_region: function
  text_hash: sha256:a667d201b2290b8bd24e6e7724fbc5810f687829dfd16e3f97a84ba045520f77
  body_hash: sha256:e2df1e0ea35a145f2ab1441ed5f23b76d1fdca883bddb69eef83a16022bbfd4d

  Text:
    Only   positive values pass.

$ aristo verify --audit --strict
→ Audited 1 annotation(s) from source + .aristo/proofs/
  fresh: 1, unknown (unverified): 0, stale: 0, refuted: 0, orphan proofs: 0

ok: all verification-bearing annotations are fresh.

```
