/**
 * Copyright (c) 2026 VitruvianSoftware
 *
 * Permission is hereby granted, free of charge, to any person obtaining a copy
 * of this software and associated documentation files (the "Software"), to deal
 * in the Software without restriction, including without limitation the rights
 * to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
 * copies of the Software, and to permit persons to whom the Software is
 * furnished to do so, subject to the following conditions:
 *
 * The above copyright notice and this permission notice shall be included in
 * all copies or substantial portions of the Software.
 *
 * THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
 * IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
 * FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
 * AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
 * LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
 * OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
 * SOFTWARE.
 */

import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";

const __dirname = dirname(fileURLToPath(import.meta.url));
const bridgeTemplatePath = join(
  __dirname,
  "..",
  "upstream",
  "plugins",
  "agents",
  "bridges",
  "opencode.js",
);

function loadRenderedBridge(relayLogPath, relayDecisionPath) {
  const dir = mkdtempSync(join(tmpdir(), "dashhub-opencode-bridge-"));
  const relayScript = join(dir, "relay.mjs");
  writeFileSync(
    relayScript,
    `
import { appendFileSync, existsSync, readFileSync } from "node:fs";
let raw = "";
for await (const chunk of process.stdin) raw += chunk;
appendFileSync(${JSON.stringify(relayLogPath)}, raw + "\\n");
if (${JSON.stringify(relayDecisionPath)} && existsSync(${JSON.stringify(relayDecisionPath)})) {
  const payload = JSON.parse(raw || "{}");
  if (payload.hook_event_name === "PermissionRequest") {
    process.stdout.write(readFileSync(${JSON.stringify(relayDecisionPath)}, "utf8"));
  }
}
`,
    "utf8",
  );
  const template = readFileSync(bridgeTemplatePath, "utf8");
  assert.ok(
    template.includes("{RELAY}"),
    "opencode.js template must keep the {RELAY} placeholder for install.py",
  );
  const rendered = template.replace(
    "{RELAY}",
    JSON.stringify([process.execPath, relayScript]),
  );
  const modulePath = join(dir, "dashhub.mjs");
  writeFileSync(modulePath, rendered, "utf8");
  return {
    dir,
    importPlugin: () => import(pathToFileURL(modulePath).href),
  };
}

// Polls `stillMissing`, which returns the names of what has not happened yet,
// until it returns none. On timeout the failure names what never arrived.
async function waitForAll(stillMissing, timeoutMs = 20000) {
  const deadline = Date.now() + timeoutMs;
  for (;;) {
    const missing = stillMissing();
    if (missing.length === 0) return;
    if (Date.now() >= deadline) {
      assert.fail(
        `Timed out after ${timeoutMs} ms waiting for: ${missing.join(", ")}`,
      );
    }
    await new Promise((r) => setTimeout(r, 25));
  }
}

function readRelayEvents(logPath) {
  try {
    return readFileSync(logPath, "utf8")
      .trim()
      .split("\n")
      .filter(Boolean)
      .map((line) => JSON.parse(line));
  } catch {
    return [];
  }
}

test("opencode.js exports a valid OpenCode V2 plugin definition and keeps V1 server()", async () => {
  const dir = mkdtempSync(join(tmpdir(), "dashhub-opencode-shape-"));
  const logPath = join(dir, "events.ndjson");
  const loaded = loadRenderedBridge(logPath, null);
  try {
    const mod = await loaded.importPlugin();
    const plugin = mod.default;
    assert.equal(typeof plugin, "object");
    assert.notEqual(plugin, null);
    assert.equal(plugin.id, "dashhub");
    assert.equal(typeof plugin.setup, "function");
    assert.equal(typeof plugin.server, "function");
    assert.equal(mod.DashHubPlugin, plugin.server);
  } finally {
    rmSync(loaded.dir, { recursive: true, force: true });
    rmSync(dir, { recursive: true, force: true });
  }
});

test("OpenCode V2 setup() bridges events, tool hooks, permissions, forms, diffs, and cleanup", async () => {
  const dir = mkdtempSync(join(tmpdir(), "dashhub-opencode-v2-"));
  const logPath = join(dir, "events.ndjson");
  const decisionPath = join(dir, "decision.json");
  writeFileSync(
    decisionPath,
    JSON.stringify({
      hookSpecificOutput: {
        decision: {
          behavior: "allow",
          lists: [["Option B"], ["Alpha", "Beta"]],
        },
      },
    }),
    "utf8",
  );
  const loaded = loadRenderedBridge(logPath, decisionPath);

  try {
    const { default: plugin } = await loaded.importPlugin();

    const toolHooks = new Map();
    const permissionReplies = [];
    const formReplies = [];
    const formCancels = [];
    let aborted = false;

    const queue = [];
    let wake = null;
    const pushEvent = (ev) => {
      queue.push(ev);
      if (wake) {
        const fn = wake;
        wake = null;
        fn();
      }
    };

    const ctx = {
      location: { directory: "/tmp/test-project" },
      tool: {
        async hook(name, cb) {
          toolHooks.set(name, cb);
          return { async dispose() {} };
        },
      },
      permission: {
        async reply(req) {
          permissionReplies.push(req);
        },
      },
      session: {
        form: {
          async reply(req) {
            formReplies.push(req);
          },
          async cancel(req) {
            formCancels.push(req);
          },
        },
      },
      vcs: {
        async diff() {
          return {
            data: [
              {
                file: "src/app.ts",
                additions: 3,
                deletions: 1,
                patch: "@@ -1 +1,3 @@\n-old\n+new\n",
              },
            ],
          };
        },
      },
      event: {
        subscribe({ signal }) {
          signal.addEventListener("abort", () => {
            aborted = true;
            if (wake) {
              const fn = wake;
              wake = null;
              fn();
            }
          });
          return {
            [Symbol.asyncIterator]() {
              return {
                async next() {
                  while (!queue.length && !signal.aborted) {
                    await new Promise((r) => {
                      wake = r;
                    });
                  }
                  if (signal.aborted && !queue.length) {
                    return { value: undefined, done: true };
                  }
                  return { value: queue.shift(), done: false };
                },
              };
            },
          };
        },
      },
    };

    const cleanup = await plugin.setup(ctx);
    assert.equal(typeof cleanup, "function");
    assert.ok(toolHooks.has("execute.before"));
    assert.ok(toolHooks.has("execute.after"));

    // Drive V2 events
    pushEvent({
      type: "session.created",
      data: {
        sessionID: "ses_root",
        model: { providerID: "google", id: "gemini-4" },
      },
    });
    pushEvent({
      type: "session.renamed",
      data: { sessionID: "ses_root", title: "Fix plugins" },
    });
    pushEvent({
      type: "session.usage.updated",
      data: {
        sessionID: "ses_root",
        cost: 0.12,
        tokens: {
          input: 100,
          output: 50,
          reasoning: 0,
          cache: { read: 20, write: 10 },
        },
      },
    });
    pushEvent({
      type: "session.created",
      data: { sessionID: "ses_child", parentID: "ses_root", title: "Helper" },
    });
    pushEvent({
      type: "session.compaction.started",
      data: { sessionID: "ses_root", reason: "auto" },
    });
    pushEvent({
      type: "session.compaction.ended",
      data: { sessionID: "ses_root", reason: "auto", text: "summary" },
    });
    pushEvent({
      type: "permission.asked",
      data: {
        id: "perm_1",
        sessionID: "ses_root",
        action: "shell",
        resources: ["rm -rf /tmp/foo"],
        metadata: { command: "rm -rf /tmp/foo" },
      },
    });
    pushEvent({
      type: "form.created",
      data: {
        form: {
          id: "form_1",
          sessionID: "ses_root",
          title: "Pick options",
          fields: [
            {
              key: "env",
              title: "Environment",
              type: "string",
              options: [
                { value: "dev", label: "Option A" },
                { value: "prod", label: "Option B" },
              ],
            },
            {
              key: "flags",
              title: "Flags",
              type: "multiselect",
              options: [
                { value: "a", label: "Alpha" },
                { value: "b", label: "Beta" },
              ],
            },
          ],
        },
      },
    });
    pushEvent({
      type: "session.execution.succeeded",
      data: { sessionID: "ses_child" },
    });
    pushEvent({
      type: "session.idle",
      data: { sessionID: "ses_root" },
    });

    // Drive V2 tool hooks
    toolHooks.get("execute.before")({
      sessionID: "ses_root",
      callID: "call_1",
      tool: "read",
      input: { path: "README.md" },
    });
    toolHooks.get("execute.after")({
      sessionID: "ses_root",
      callID: "call_1",
      tool: "read",
      status: "completed",
    });

    // The bridge starts one relay process per event and does not wait for it
    // (`run` in opencode.js), so the log fills in any order, some of it after
    // the replies below have arrived. Wait for every event this test expects,
    // not a sample of them: an event the wait leaves out is one the test can
    // look for before its relay has written it.
    const expectedEvents = {
      "SessionStart for ses_root": (e) =>
        e.hook_event_name === "SessionStart" && e.session_id === "ses_root",
      "SessionUpdate with the new title": (e) =>
        e.hook_event_name === "SessionUpdate" && e.title === "Fix plugins",
      "SessionUpdate with model and cost": (e) =>
        e.hook_event_name === "SessionUpdate" &&
        e.model === "gemini-4" &&
        e.cost === 0.12,
      "SubagentStart for ses_child": (e) =>
        e.hook_event_name === "SubagentStart" &&
        e.session_id === "ses_root" &&
        e.agent_id === "ses_child",
      "SubagentStop for ses_child": (e) =>
        e.hook_event_name === "SubagentStop" &&
        e.session_id === "ses_root" &&
        e.agent_id === "ses_child",
      "PreCompact (auto)": (e) =>
        e.hook_event_name === "PreCompact" && e.trigger === "auto",
      "PostCompact for ses_root": (e) =>
        e.hook_event_name === "PostCompact" && e.session_id === "ses_root",
      "PreToolUse for call_1": (e) =>
        e.hook_event_name === "PreToolUse" &&
        e.tool_name === "read" &&
        e.tool_use_id === "call_1",
      "PostToolUse with the call's input": (e) =>
        e.hook_event_name === "PostToolUse" &&
        e.tool_name === "read" &&
        e.tool_input?.path === "README.md",
      "SessionDiff with src/app.ts": (e) =>
        e.hook_event_name === "SessionDiff" &&
        e.files?.[0]?.file === "src/app.ts",
    };
    await waitForAll(() => {
      const events = readRelayEvents(logPath);
      const missing = Object.entries(expectedEvents)
        .filter(([, matches]) => !events.some(matches))
        .map(([name]) => name);
      if (permissionReplies.length === 0) missing.push("the permission reply");
      if (formReplies.length === 0) missing.push("the form reply");
      return missing;
    });

    assert.deepEqual(permissionReplies, [
      { sessionID: "ses_root", requestID: "perm_1", decision: "once" },
    ]);
    assert.deepEqual(formReplies, [
      {
        sessionID: "ses_root",
        formID: "form_1",
        answer: { env: "prod", flags: ["a", "b"] },
      },
    ]);
    assert.equal(formCancels.length, 0);

    cleanup();
    assert.equal(aborted, true, "cleanup must abort the event subscription");
  } finally {
    rmSync(loaded.dir, { recursive: true, force: true });
    rmSync(dir, { recursive: true, force: true });
  }
});
