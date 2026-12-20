# Aristo in Pi

Pi advertises names and descriptions, then reads a matching skill on demand.
Use `/skill:aristo-help` explicitly or add a request after a skill name.
Check diagnostics for collisions. Review local files before trusting the
project: extensions run as you. Use `/reload` from this directory on stock
Pi. Shipyard needs host support; otherwise give the agent the absolute
`.pi/skills/<name>/SKILL.md` path and project cwd. The extension offers
advisory review hints, edit nudges and cached status, not permission gates.
Start Pi with `ARISTO_PI_DISABLE=1` to turn the extension off.

{{## The skills|## Example scenario flows}}

## Example scenario flows

- New project: `aristo init` → `aristo lang --file <path>` → `/skill:aristo-authoring`.
  TS/JS uses `// @aristo intent("…", verify = "neural", id = "…")` above
  the target; no npm package or Rust macro. Refresh with permission via
  `aristo stamp --skip-canon`, then check the expected ids and counts.
- Review changes: `/skill:aristo-authored-review` → scoped critique or review now.
- Verify: `/skill:aristo-verify` → changed or all, neural locally; full
  or both require explicit authorization and server support. Submission writes
  proofs **before** review. A refutation needs evidence and a fix-or-waive
  decision. Neither review nor invoking a skill implies a commit or sign-in.

{{## Notes|}}
