# ADR: Pi as a project-only agent target

**Status:** Implemented (Alpha). Reviewed separately from the [TypeScript front-end](./typescript-frontend.md).
**Driver:** Let Pi users author, review and verify claims with the same bundled skills as other agents, without a global install or a trust change.

## Context

`aristo install-skills` supports Claude Code, Cursor, Codex, OpenCode and Antigravity. Pi (`@earendil-works/pi-coding-agent`) loads project skills from `.pi/skills/` and TypeScript extensions from `.pi/extensions/`. An extension runs with the user's permissions, so loading one is the project owner's trust decision.

Neither TypeScript support nor the CI audit depends on Pi. This record is separate so that the agent target can be reviewed as its own product decision.

## Decision

From the project root, `aristo install-skills --agent pi` installs nine project-only skills under `.pi/skills/` and an advisory extension at `.pi/extensions/aristo.ts`. It doesn't grant trust or change global settings. `--user` is refused for Pi, and global checks and updates leave it alone.

- **Skills.** They are rendered from the same bundled protocol sections as the other agents' skills. The renderer checks section order and translates invocations such as `/aristo-verify` to `/skill:aristo-verify` without changing source paths. Authoring and review ask for a decision before applying a change; verification and critique separate worker tasks from decisions reserved for the owner.
- **Ownership.** Each installed file carries a management header and a payload hash. Install, check, update and uninstall inspect the whole bundle before writing anything. A foreign file at a managed path or a locally edited file is reported and left in place, so edits survive upgrades and uninstall.
- **Extension.** In a trusted Pi project it can show skill updates, review reminders, nudges and the cached statusline. It doesn't verify claims, enforce CI policy or send prompt text or tool inputs to the CLI. `ARISTO_PI_DISABLE=1` disables its hooks. Review it before loading it: it runs as the user.
- **Walker.** The installer and the source walk share the reserved path `.pi/extensions/aristo.ts`. Indexing, freshness checks and coverage skip that file, even in nested packages. Neighbouring extensions remain ordinary source.
- **Dispatch.** Neural dispatch names the verification command of the project skills that are installed: `/skill:aristo-verify` for Pi, `/aristo-verify` for Claude Code, both when both are installed, and a neutral instruction otherwise.

## Alternatives considered

- **User-scope install.** Resources under the home directory would apply to every project, including untrusted ones. Project scope keeps the trust decision with the project.
- **Skills without an extension.** Possible, but Pi users would lose the staleness and review reminders that Claude Code gets from its SessionStart hook.
- **An extension that verifies.** Verification would then depend on an agent session. The CLI remains the only writer of proofs, and the CI audit remains the gate.

## Consequences

Installing these files doesn't enable Shipyard desktop integration. Its host must explicitly support trusted project resources and forward status updates.

CI runs the extension's tests (`crates/aristo-cli/src/skills/pi/aristo.test.mjs`) on Node 24 against a fake CLI. Rust tests pin the rendered bundle, ownership checks and repairs.
