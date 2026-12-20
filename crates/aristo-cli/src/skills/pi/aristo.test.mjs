// node --test aristo.test.mjs (Node >= 22.18, POSIX)
import test from "node:test";
import assert from "node:assert/strict";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import aristo from "./aristo.ts";

const fake = `#!${process.execPath}
const fs = require("node:fs");
const args = process.argv.slice(2).join(" ");
const input = fs.readFileSync(0, "utf8");
const env = process.env;
if (env.ARISTO_NO_UPDATE_NOTIFIER !== "1" || env.NO_COLOR !== "1") process.exit(1);
fs.appendFileSync("calls", JSON.stringify([args, input]) + "\\n");
function hook(hookEventName, additionalContext) {
  console.log(JSON.stringify({hookSpecificOutput: {hookEventName, additionalContext}}));
}
if (env.MODE === "slow") setTimeout(() => console.log("aristo  too late"), 5000);
else if (env.MODE === "invalid") {
  if (args === "statusline") console.log("aristo  bad\\nline");
  else if (args.startsWith("install")) hook("Other", "wrong event");
  else console.log("not JSON or tagged text");
} else if (env.MODE === "overflow") {
  process.stderr.write("x".repeat(18000));
  console.log("aristo  truncated");
} else if (args === "statusline") console.log("aristo  2 review");
else if (args.startsWith("install-skills --hook-format")) hook("SessionStart", "Offer update");
else if (args === "session active --hook-format") console.log("<system-reminder>proof-review</system-reminder>");
else if (args.startsWith("nudge")) {
  fs.writeFileSync("busy", "", {flag: "wx"});
  setTimeout(() => {
    fs.unlinkSync("busy");
    if (args.endsWith("post-tool-use")) hook("PostToolUse", "Consider intent");
    if (args.endsWith("session-start")) hook("SessionStart", "unexpected baseline output");
    if (args.endsWith("user-prompt-submit")) hook("UserPromptSubmit", "Review backlog");
    fs.appendFileSync("nudged", "1");
  }, 20);
}
`;

function fixture(t, { ui = true, trusted = true, initialized = true, binary = true, mode } = {}) {
  const cwd = mkdtempSync(join(tmpdir(), "aristo pi "));
  const statuses = [];
  const events = new Map();
  const ctx = { cwd, isProjectTrusted: () => trusted, hasUI: ui,
    ui: ui ? { setStatus: (...args) => statuses.push(args) } : undefined };
  const emit = (name, event = {}) => events.get(name)?.(event, ctx);
  const path = (p) => join(cwd, p);
  const read = (p) => existsSync(path(p)) ? readFileSync(path(p), "utf8") : "";
  if (initialized) writeFileSync(path("aristo.toml"), "");
  if (binary) writeFileSync(path("aristo"), fake, { mode: 0o755 });
  const env = process.env;
  process.env = { ...env, PATH: cwd, SHIPYARD_PI_WORKER: "0", ARISTO_PI_DISABLE: "0", MODE: mode };
  t.after(() => {
    emit("session_shutdown");
    process.env = env;
    rmSync(cwd, { recursive: true, force: true });
  });
  aristo({ on: (name, cb) => events.set(name, cb) });
  function prompt(source = "interactive", messageType = "user") {
    const result = emit("input", { source, text: "private" });
    assert.ok(result === undefined || result.action === "continue");
    assert.equal(emit("before_agent_start", { messageType, prompt: "private" }), undefined);
  }
  const context = () => emit("context", { messages: [] })?.messages.at(-1)?.content;
  const calls = () => read("calls").trim().split("\n").filter(Boolean).map(line => JSON.parse(line));
  return { emit, prompt, context, statuses, calls, read };
}

async function until(predicate) {
  for (let i = 0; i < 150; i++) {
    if (predicate()) return;
    await delay(20);
  }
  assert.fail("timed out waiting for Aristo");
}

test("successful writes only, nested IDs deduped, serial nudges and coalesced status", async t => {
  const { emit, prompt, context, statuses, calls, read } = fixture(t);
  emit("session_start", { reason: "startup" });
  await until(() => statuses.length);
  assert.deepEqual(statuses, [["aristo", "aristo  2 review"]]);
  for (const [toolName, toolCallId, isError] of [
    ["write", "x", true], ["bash", "y", false], ["read", "z", false], ["codemode", "p", false],
    ["edit", "p/1", false], ["edit", "p/1", false], ["write", "p/2", false]
  ]) {
    assert.equal(emit("tool_result", { toolName, toolCallId, isError, parentToolCallId: "p" }), undefined);
  }
  emit("agent_settled");
  await until(() => statuses.length === 2);
  prompt("extension");
  prompt("rpc", "custom");
  assert.equal(context(), undefined);
  prompt("rpc");
  await until(() => read("nudged").length === 4);
  await delay(50);
  assert.deepEqual(calls().filter(([cmd]) => cmd.startsWith("nudge")), [
    ["nudge --event session-start", ""],
    ["nudge --event post-tool-use", '{"tool_name":"Edit"}'],
    ["nudge --event post-tool-use", '{"tool_name":"Write"}'],
    ["nudge --event user-prompt-submit", ""]
  ]);
  const msg = context();
  for (const hint of ["Offer update", "proof-review", "Review backlog", "Consider intent"]) {
    assert.equal(msg.split(hint).length, 2);
  }
  assert.doesNotMatch(msg, /system-reminder|private|unexpected baseline/);
  assert.equal(context(), undefined);
  emit("tool_result", { toolName: "edit", toolCallId: "p/1", isError: false });
  await delay(150);
  assert.equal(calls().filter(([cmd]) => cmd.endsWith("post-tool-use")).length, 2);
  emit("session_shutdown");
  assert.deepEqual(statuses.at(-1), ["aristo", undefined]);
});

test("no UI still receives context; reload does not reset baseline", async t => {
  const { emit, prompt, context, read, calls } = fixture(t, { ui: false });
  emit("session_start", { reason: "reload" });
  prompt();
  await until(() => read("nudged").length === 1);
  await delay(50);
  assert.match(context(), /Review backlog/);
  assert.ok(!calls().some(([cmd]) => cmd.endsWith("session-start") || cmd === "statusline"));
});

for (const opts of [{ binary: false }, { initialized: false }, { trusted: false },
  { mode: "worker" }, { mode: "off" }, { mode: "invalid" }, { mode: "overflow" }]) {
  test("silent: " + JSON.stringify(opts), async t => {
    const { emit, prompt, context, statuses, calls } = fixture(t, opts);
    if (opts.mode === "worker") process.env.SHIPYARD_PI_WORKER = "1";
    if (opts.mode === "off") process.env.ARISTO_PI_DISABLE = "1";
    emit("session_start", { reason: "startup" });
    prompt();
    emit("agent_settled");
    await delay(350);
    if (!["invalid", "overflow"].includes(opts.mode)) assert.deepEqual(calls(), []);
    else assert.ok(calls().length > 0);
    assert.equal(context(), undefined);
    assert.ok(statuses.every(([, text]) => text === undefined));
  });
}

test("steering never starts a nudge; clearing stale RPC status requires no dialog", async t => {
  const { emit, statuses, calls } = fixture(t);
  emit("session_start", { reason: "startup" });
  await until(() => statuses.length === 1);
  emit("input", { source: "rpc", streamingBehavior: "steer" });
  emit("before_agent_start", { messageType: "user" });
  process.env.MODE = "invalid";
  emit("agent_settled");
  await until(() => statuses.length === 2);
  assert.deepEqual(statuses[1], ["aristo", undefined]);
  assert.ok(!calls().some(([cmd]) => cmd.includes("user-prompt-submit")));
});

test("hung CLI times out, shutdown cancels work without reviving stale status", async t => {
  const { emit, prompt, statuses, calls } = fixture(t, { mode: "slow" });
  emit("session_start", { reason: "startup" });
  prompt();
  await until(() => calls().some(([cmd]) => cmd === "statusline"));
  process.env.MODE = "";
  emit("agent_settled");
  await until(() => statuses.some(([, v]) => v === "aristo  2 review"));
  emit("agent_settled");
  emit("session_shutdown");
  await delay(200);
  assert.deepEqual(statuses.at(-1), ["aristo", undefined]);
  assert.ok(!statuses.some(([, v]) => v === "aristo  too late"));
});
