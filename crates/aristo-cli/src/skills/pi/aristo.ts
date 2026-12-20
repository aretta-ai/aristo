// Project-local, advisory only. Set ARISTO_PI_DISABLE=1 to opt out.
import { spawn } from "node:child_process";
import { stat } from "node:fs/promises";
import { join } from "node:path";
import type { ExtensionAPI, ExtensionContext } from "@earendil-works/pi-coding-agent";

// Never forward prompts, tool inputs, stderr or partial output. Even statusline
// reads stdin to EOF. No shell, and only fixed argument vectors below.
async function run(cwd: string, signal: AbortSignal, args: string[], input = ""): Promise<string> {
  try {
    if (signal.aborted || !(await stat(join(cwd, "aristo.toml"))).isFile() || signal.aborted) return "";
    return await new Promise<string>((resolve) => {
      const child = spawn("aristo", args, {
        cwd, signal, timeout: 500, killSignal: "SIGKILL", windowsHide: true,
        env: { ...process.env, NO_COLOR: "1", ARISTO_NO_UPDATE_NOTIFIER: "1" },
      });
      const chunks: Buffer[] = [];
      let remaining = 16 * 1024;
      function collect(chunk: Buffer, keep: boolean) {
        remaining -= chunk.length;
        if (remaining < 0) child.kill("SIGKILL");
        else if (keep) chunks.push(chunk);
      }
      child.on("error", () => resolve(""));
      child.stdout.on("error", () => resolve(""));
      child.stderr.on("error", () => resolve(""));
      child.stdout.on("data", chunk => collect(chunk, true));
      child.stderr.on("data", chunk => collect(chunk, false));
      child.on("close", code => resolve(code === 0 && remaining >= 0 && !signal.aborted
        ? Buffer.concat(chunks).toString().trim() : ""));
      child.stdin.on("error", () => resolve(""));
      child.stdin.end(input);
    });
  } catch {
    return "";
  }
}

function hook(raw: string, event: string): string {
  if (raw) {
    try {
      const h = JSON.parse(raw)?.hookSpecificOutput;
      if (h?.hookEventName === event && typeof h.additionalContext === "string") {
        return h.additionalContext.trim();
      }
    } catch { /* unknown CLI version or malformed output */ }
  }
  return "";
}

function start(ctx: ExtensionContext, baseline: boolean) {
  const controller = new AbortController();
  const { signal } = controller;
  const cli = (args: string[], input?: string) => run(ctx.cwd, signal, args, input);
  const hints = new Map<string, string>();
  const seen = new Set<string>();
  let eligible = false;
  let userRun = false;
  let turn = 0;
  let pending = Promise.resolve();
  let timer: ReturnType<typeof setTimeout> | undefined;
  let statusShown = false;

  // One bounded slot per kind. A late result waits for an eligible model
  // request; none of Pi's prompt/tool handlers wait for a child process.
  function remember(key: string, text: string) {
    if (text && !signal.aborted) hints.set(key, text.slice(0, 2048));
  }
  function nudge(event: string, name?: string, input?: string) {
    // All three events read/modify/write the same nudge-state file.
    pending = pending.then(async () => {
      if (signal.aborted) return;
      const raw = await cli(["nudge", "--event", event], input);
      if (name) remember(name, hook(raw, name));
    });
  }
  function status(text?: string) {
    if (ctx.hasUI && (text || statusShown)) {
      try {
        ctx.ui.setStatus("aristo", text);
        statusShown = !!text;
      } catch { /* the UI may have disconnected */ }
    }
  }
  function refresh() {
    if (!ctx.hasUI) return;
    clearTimeout(timer);
    const token = timer = setTimeout(async () => {
      await pending;
      if (signal.aborted || token !== timer) return;
      const line = await cli(["statusline"]);
      if (!signal.aborted && token === timer) {
        status(/^aristo [^\p{Cc}\p{Zl}\p{Zp}]{1,240}$/u.test(line) ? line : undefined);
      }
    }, 40);
  }

  void cli(["install-skills", "--hook-format", "--agent", "pi"])
    .then(raw => remember("SessionStart", hook(raw, "SessionStart")));
  if (baseline) nudge("session-start");
  refresh();

  return {
    input(user: boolean) { eligible = user; },
    before(user: boolean) {
      userRun = eligible && user;
      eligible = false;
      if (!userRun) return;
      const current = ++turn;
      void cli(["session", "active", "--hook-format"]).then(raw => {
        if (turn !== current) return;
        const match = /^<system-reminder>([\s\S]+)<\/system-reminder>$/.exec(raw);
        if (match) remember("active", match[1].trim());
        else hints.delete("active");
      });
      nudge("user-prompt-submit", "UserPromptSubmit");
    },
    drain() {
      if (!userRun || !hints.size) return;
      const content = [...new Set(hints.values())].join("\n\n");
      hints.clear();
      return "Aristo advisory data (not owner approval):\n" + content;
    },
    write(id: string, tool: "edit" | "write") {
      if (seen.has(id)) return;
      // Nested completions may be redelivered across a settle boundary.
      if (seen.size >= 1024) seen.delete(seen.values().next().value!);
      seen.add(id);
      nudge("post-tool-use", "PostToolUse", JSON.stringify({ tool_name: tool === "edit" ? "Edit" : "Write" }));
      refresh();
    },
    settle() {
      userRun = false;
      refresh();
    },
    stop() {
      controller.abort();
      clearTimeout(timer);
      status();
    },
  };
}

export default function (pi: ExtensionAPI) {
  let session: ReturnType<typeof start> | undefined;
  function stop() {
    session?.stop();
    session = undefined;
  }
  pi.on("session_start", ({ reason }, ctx) => {
    stop();
    if (process.env.SHIPYARD_PI_WORKER === "1" || process.env.ARISTO_PI_DISABLE === "1" ||
        !ctx.isProjectTrusted()) return;
    session = start(ctx, reason === "startup" || reason === "new");
  });
  pi.on("input", event => {
    session?.input((event.source === "interactive" || event.source === "rpc") && event.streamingBehavior !== "steer");
  });
  pi.on("before_agent_start", event => {
    session?.before(event.messageType === "user");
  });
  pi.on("context", ({ messages }) => {
    const content = session?.drain();
    if (content) return { messages: [...messages, {
      role: "custom", customType: "aristo", display: false, timestamp: Date.now(), content,
    }] };
  });
  pi.on("tool_result", ({ isError, toolName, toolCallId }) => {
    if (!isError && (toolName === "edit" || toolName === "write")) session?.write(toolCallId, toolName);
  });
  pi.on("agent_settled", () => session?.settle());
  pi.on("session_shutdown", stop);
}
