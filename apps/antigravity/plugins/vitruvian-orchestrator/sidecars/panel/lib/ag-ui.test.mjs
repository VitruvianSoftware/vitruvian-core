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
import {
  appendFileSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

import {
  A2UI_PROTOCOL_VERSION,
  AGUI_PROTOCOL_VERSION,
  applyJsonPatch,
  buildA2uiFlowSummarySurface,
  buildAgUiInitialEvents,
  buildAgUiTransitionEvents,
  computeJsonPatch,
  formatSseEvent,
} from "./ag-ui.mjs";
import { createStandaloneServer } from "../main.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));

test("computeJsonPatch and applyJsonPatch round-trip nested objects, arrays, removals, and JSON Pointer escaping", () => {
  const prev = {
    phase: "plan",
    "a/b": { "c~d": 1, removedKey: "gone" },
    tasks: [
      { n: 1, title: "First", state: "ready" },
      { n: 2, title: "Second", state: "waiting" },
      { n: 3, title: "Third", state: "waiting" },
    ],
    tags: ["alpha", "beta"],
  };

  const next = {
    phase: "delegate",
    "a/b": { "c~d": 2, addedKey: [true, null] },
    tasks: [
      { n: 1, title: "First", state: "accepted" },
      { n: 2, title: "Second", state: "running" },
    ],
    tags: ["alpha", "beta", "gamma", "delta"],
  };

  const ops = computeJsonPatch(prev, next);
  assert.ok(ops.length > 0);
  // Ensure deterministic ~1 / ~0 escaping for "/" and "~"
  assert.ok(
    ops.some((op) => op.path === "/a~1b/c~0d" && op.op === "replace"),
    `expected escaped JSON Pointer in ${JSON.stringify(ops)}`,
  );
  assert.ok(
    ops.some((op) => op.path === "/a~1b/removedKey" && op.op === "remove"),
  );
  assert.ok(ops.some((op) => op.path === "/a~1b/addedKey" && op.op === "add"));

  // Non-mutating round trip
  const prevCopy = JSON.parse(JSON.stringify(prev));
  const patched = applyJsonPatch(prev, ops);
  assert.deepEqual(prev, prevCopy);
  assert.deepEqual(patched, next);

  // Identical values yield empty patch
  assert.deepEqual(computeJsonPatch(next, next), []);

  // Root replacement (null -> object -> null)
  const nullToObj = computeJsonPatch(null, { hello: "world" });
  assert.deepEqual(applyJsonPatch(null, nullToObj), { hello: "world" });
  const objToNull = computeJsonPatch({ hello: "world" }, null);
  assert.deepEqual(applyJsonPatch({ hello: "world" }, objToNull), null);

  // Prototype-safety with __proto__ and constructor keys
  const protoPrev = JSON.parse('{"__proto__":{"x":1},"constructor":"a"}');
  const protoNext = JSON.parse('{"__proto__":{"x":2},"constructor":"b"}');
  const protoOps = computeJsonPatch(protoPrev, protoNext);
  const protoPatched = applyJsonPatch(protoPrev, protoOps);
  assert.equal(
    Object.getOwnPropertyDescriptor(protoPatched, "__proto__")?.value.x,
    2,
  );
  assert.equal(protoPatched.constructor, "b");
  assert.equal({}.x, undefined);
});

test("buildA2uiFlowSummarySurface builds compact A2UI v0.9 surface summarizing phase, progress, spend, and stalls", () => {
  const emptySurface = buildA2uiFlowSummarySurface(null);
  assert.equal(emptySurface.version, A2UI_PROTOCOL_VERSION);
  assert.equal(emptySurface.messages.length, 3);
  assert.ok(emptySurface.messages[0].createSurface);
  assert.equal(emptySurface.messages[1].updateDataModel.value.hasFlow, false);

  const activeSurface = buildA2uiFlowSummarySurface({
    hasFlow: true,
    conversationId: "conv-123",
    title: "AG-UI Stream",
    phase: "review",
    accepted: 2,
    totalTasks: 4,
    remaining: 2,
    spend: { total: 1.75, unpriced: { runs: 0, tokens: 0 } },
    stalls: [
      {
        id: "w-1",
        agent: "wren",
        state: "stalled",
        idleMs: 920000,
        lastActivityAt: 1000,
      },
      {
        id: "w-2",
        agent: "scout",
        state: "active",
        idleMs: 1000,
        lastActivityAt: 2000,
      },
    ],
    flow: { title: "AG-UI Stream", phase: "review", closedAt: null },
  });

  assert.equal(activeSurface.version, "v0.9");
  assert.equal(activeSurface.surfaceId, "orchestrator-flow-conv-123");
  const dataModel = activeSurface.messages[1].updateDataModel.value;
  assert.equal(dataModel.phase, "review");
  assert.equal(dataModel.progress.accepted, 2);
  assert.equal(dataModel.progress.total, 4);
  assert.equal(dataModel.progress.remaining, 2);
  assert.equal(dataModel.spend.totalUsd, 1.75);
  assert.equal(dataModel.stalls.count, 1);
  assert.equal(dataModel.stalls.runs[0].agent, "wren");
  assert.equal(dataModel.finished, false);
});

test("buildAgUiInitialEvents and buildAgUiTransitionEvents emit expected AG-UI lifecycle, delta, custom, and finish events", () => {
  const s0 = {
    conversationId: "conv-1",
    hasFlow: true,
    title: "Demo",
    phase: "plan",
    accepted: 0,
    totalTasks: 2,
    remaining: 2,
    posts: [],
    stalls: [],
    spend: { total: 0, unpriced: { runs: 0, tokens: 0 } },
    flow: {
      title: "Demo",
      phase: "plan",
      closedAt: null,
      posts: [],
    },
    now: 1000,
  };

  const initial = buildAgUiInitialEvents(s0, {
    threadId: "t-1",
    runId: "r-1",
    now: 1000,
  });
  assert.deepEqual(
    initial.map((e) => e.type),
    ["RUN_STARTED", "STEP_STARTED", "STATE_SNAPSHOT", "CUSTOM"],
  );
  assert.equal(initial[0].protocolVersion, AGUI_PROTOCOL_VERSION);
  assert.equal(initial[0].threadId, "t-1");
  assert.equal(initial[0].runId, "r-1");
  assert.equal(initial[1].stepName, "plan");
  assert.deepEqual(initial[2].snapshot, s0);
  assert.equal(initial[3].name, "vitruvian.a2ui.surface");
  assert.equal(
    formatSseEvent(initial[0]),
    `data: ${JSON.stringify(initial[0])}\n\n`,
  );

  // Transition: phase change + new post + newly stalled run
  const post1 = {
    seq: 1,
    at: 2000,
    from: "wren",
    text: "Patch ready @lead",
    to: ["lead"],
    kind: "result",
    replyTo: null,
    channel: "main",
  };
  const stall1 = {
    id: "worker-1",
    agent: "scout",
    title: "Run tests",
    taskN: 2,
    lastActivityAt: 1000,
    idleMs: 950_000,
    state: "stalled",
  };
  const s1 = {
    ...s0,
    phase: "delegate",
    posts: [post1],
    stalls: [stall1],
    spend: { total: 0.42, unpriced: { runs: 0, tokens: 0 } },
    flow: {
      ...s0.flow,
      phase: "delegate",
      posts: [post1],
    },
    now: 2000,
  };

  const t1 = buildAgUiTransitionEvents(s0, s1, {
    threadId: "t-1",
    runId: "r-1",
    now: 2000,
  });
  assert.deepEqual(
    t1.map((e) => (e.type === "CUSTOM" ? `${e.type}:${e.name}` : e.type)),
    [
      "STEP_FINISHED",
      "STEP_STARTED",
      "STATE_DELTA",
      "CUSTOM:vitruvian.board.post",
      "CUSTOM:vitruvian.stall.detected",
      "CUSTOM:vitruvian.a2ui.surface",
    ],
  );
  assert.equal(t1[0].stepName, "plan");
  assert.equal(t1[1].stepName, "delegate");
  const deltaEvent = t1.find((e) => e.type === "STATE_DELTA");
  assert.deepEqual(applyJsonPatch(s0, deltaEvent.delta), s1);
  assert.deepEqual(
    t1.find((e) => e.name === "vitruvian.board.post").value,
    post1,
  );
  assert.deepEqual(
    t1.find((e) => e.name === "vitruvian.stall.detected").value,
    stall1,
  );

  // Repeat transition with same stall & no summary change does not re-emit stall or post
  const s2 = {
    ...s1,
    flow: { ...s1.flow, closedAt: 3000, finished: true },
    phase: "close",
    accepted: 2,
    remaining: 0,
    now: 3000,
  };
  const t2 = buildAgUiTransitionEvents(s1, s2, {
    threadId: "t-1",
    runId: "r-1",
    now: 3000,
  });
  assert.ok(
    t2.some((e) => e.type === "STEP_FINISHED" && e.stepName === "delegate"),
  );
  assert.ok(
    t2.some((e) => e.type === "STEP_STARTED" && e.stepName === "close"),
  );
  assert.ok(!t2.some((e) => e.name === "vitruvian.stall.detected"));
  assert.ok(!t2.some((e) => e.name === "vitruvian.board.post"));
  assert.equal(t2[t2.length - 1].type, "RUN_FINISHED");
});

function createSseReader(response) {
  const reader = response.body.getReader();
  const decoder = new TextDecoder();
  let buffer = "";
  const queue = [];

  async function pumpUntil(predicate, timeoutMs = 4000) {
    const deadline = Date.now() + timeoutMs;
    while (true) {
      while (true) {
        const sepIdx = buffer.indexOf("\n\n");
        if (sepIdx === -1) break;
        const frame = buffer.slice(0, sepIdx);
        buffer = buffer.slice(sepIdx + 2);
        for (const line of frame.split("\n")) {
          if (line.startsWith("data: ")) {
            queue.push(JSON.parse(line.slice(6)));
          }
        }
      }
      if (predicate(queue)) {
        return [...queue];
      }
      const remainingMs = deadline - Date.now();
      if (remainingMs <= 0) {
        throw new Error(
          `Timed out waiting for SSE events. Received so far: ${JSON.stringify(
            queue.map((e) =>
              e.type === "CUSTOM" ? `${e.type}:${e.name}` : e.type,
            ),
          )}`,
        );
      }
      const readPromise = reader.read();
      let timer;
      const timeoutPromise = new Promise((_, reject) => {
        timer = setTimeout(
          () => reject(new Error("SSE read timeout")),
          remainingMs,
        );
      });
      const { value, done } = await Promise.race([
        readPromise,
        timeoutPromise,
      ]).finally(() => clearTimeout(timer));
      if (done) {
        if (predicate(queue)) return [...queue];
        throw new Error("SSE stream closed before expected event arrived");
      }
      buffer += decoder.decode(value, { stream: true });
    }
  }

  return {
    pumpUntil,
    async cancel() {
      try {
        await reader.cancel();
      } catch {
        // Ignore already-closed stream.
      }
    },
  };
}

async function startTestServer(options) {
  const server = createStandaloneServer(options);
  await new Promise((resolveListen) =>
    server.listen(0, "127.0.0.1", resolveListen),
  );
  const { port } = server.address();
  return {
    server,
    baseUrl: `http://127.0.0.1:${port}`,
    close: () => new Promise((resolveClose) => server.close(resolveClose)),
  };
}

test(
  "GET /api/ag-ui/stream and POST /api/ag-ui/run stream live SSE transitions and close cleanly",
  { timeout: 5000 },
  async () => {
    const tmpDir = mkdtempSync(join(tmpdir(), "orch-agui-sse-"));
    const flowsDir = join(tmpDir, "flows");
    mkdirSync(flowsDir, { recursive: true });
    const t0 = 1_762_600_000_000;
    const flowFile = join(flowsDir, "conv-live.jsonl");
    writeFileSync(
      flowFile,
      JSON.stringify({
        type: "plan",
        at: t0,
        title: "AG-UI Live Stream",
        tasks: [
          {
            title: "Stream patches",
            specialist: "wren",
            tier: "build",
            after: [],
          },
        ],
      }) + "\n",
      "utf8",
    );

    const srv = await startTestServer({
      flowsDir,
      agUiPollMs: 50,
      agUiKeepaliveMs: 10_000,
    });

    try {
      // 1. One-shot GET ?once=1
      const onceRes = await fetch(
        `${srv.baseUrl}/api/ag-ui/stream?cid=conv-live&once=1`,
      );
      assert.equal(onceRes.status, 200);
      assert.match(
        onceRes.headers.get("content-type") || "",
        /text\/event-stream/,
      );
      const onceText = await onceRes.text();
      const onceEvents = onceText
        .trim()
        .split("\n\n")
        .map((frame) => JSON.parse(frame.replace(/^data: /, "")));
      assert.deepEqual(
        onceEvents.map((e) => e.type),
        ["RUN_STARTED", "STEP_STARTED", "STATE_SNAPSHOT", "CUSTOM"],
      );

      // 2. Live GET stream receiving mid-run phase, task, and close transitions
      const ac = new AbortController();
      const res = await fetch(`${srv.baseUrl}/api/ag-ui/stream?cid=conv-live`, {
        signal: ac.signal,
      });
      assert.equal(res.status, 200);
      const sse = createSseReader(res);
      try {
        const initEvents = await sse.pumpUntil((evts) =>
          evts.some((e) => e.type === "STATE_SNAPSHOT"),
        );
        assert.equal(initEvents[0].type, "RUN_STARTED");
        let reconstructed = initEvents.find(
          (e) => e.type === "STATE_SNAPSHOT",
        ).snapshot;

        // 1) Accept task -> emits STATE_DELTA
        appendFileSync(
          flowFile,
          JSON.stringify({ type: "task.accept", at: t0 + 100, n: 1 }) + "\n",
          "utf8",
        );

        await sse.pumpUntil((evts) =>
          evts.some((e) => e.type === "STATE_DELTA"),
        );

        // 2) Phase transition -> emits STEP_FINISHED + STEP_STARTED + STATE_DELTA
        appendFileSync(
          flowFile,
          JSON.stringify({ type: "phase", at: t0 + 200, phase: "delegate" }) +
            "\n",
          "utf8",
        );

        await sse.pumpUntil((evts) =>
          evts.some(
            (e) => e.type === "STEP_STARTED" && e.stepName === "delegate",
          ),
        );

        // 3) Close flow -> emits RUN_FINISHED
        appendFileSync(
          flowFile,
          JSON.stringify({ type: "close", at: t0 + 300 }) + "\n",
          "utf8",
        );

        const allEvents = await sse.pumpUntil((evts) =>
          evts.some((e) => e.type === "RUN_FINISHED"),
        );

        const types = allEvents.map((e) => e.type);
        const idxStart = types.indexOf("RUN_STARTED");
        const idxSnap = types.indexOf("STATE_SNAPSHOT");
        const idxDelta = types.indexOf("STATE_DELTA");
        const idxStepFin = types.indexOf("STEP_FINISHED");
        const idxStepStart = types.indexOf("STEP_STARTED", idxStepFin);
        const idxRunFin = types.indexOf("RUN_FINISHED");

        assert.ok(idxStart >= 0 && idxStart < idxSnap);
        assert.ok(idxSnap < idxDelta);
        assert.ok(idxDelta < idxStepFin);
        assert.ok(idxStepFin < idxStepStart);
        assert.ok(idxStepStart < idxRunFin);

        // Verify STATE_DELTA patches reconstruct final state accurately
        for (const ev of allEvents) {
          if (ev.type === "STATE_DELTA") {
            reconstructed = applyJsonPatch(reconstructed, ev.delta);
          }
        }
        assert.equal(reconstructed.phase, "close");
        assert.equal(reconstructed.accepted, 1);
        assert.equal(reconstructed.flow.closedAt, t0 + 300);
      } finally {
        ac.abort();
        await sse.cancel();
      }

      // 3. POST /api/ag-ui/run with explicit threadId/runId and bounded body checks
      const oversizedRes = await fetch(`${srv.baseUrl}/api/ag-ui/run`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ cid: "a".repeat(70_000) }),
      });
      assert.equal(oversizedRes.status, 413);

      const postAc = new AbortController();
      const postRes = await fetch(`${srv.baseUrl}/api/ag-ui/run`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          threadId: "custom-thread",
          runId: "custom-run",
          cid: "conv-live",
        }),
        signal: postAc.signal,
      });
      assert.equal(postRes.status, 200);
      const postSse = createSseReader(postRes);
      try {
        const postInit = await postSse.pumpUntil((evts) =>
          evts.some((e) => e.type === "STATE_SNAPSHOT"),
        );
        assert.equal(postInit[0].type, "RUN_STARTED");
        assert.equal(postInit[0].threadId, "custom-thread");
        assert.equal(postInit[0].runId, "custom-run");

        // Verify live stream stays open on POST /api/ag-ui/run and delivers a post delta
        appendFileSync(
          flowFile,
          JSON.stringify({
            type: "post",
            at: t0 + 400,
            from: "lead",
            text: "POST run stream check",
            kind: "note",
          }) + "\n",
          "utf8",
        );
        const postEvents = await postSse.pumpUntil((evts) =>
          evts.some(
            (e) => e.type === "CUSTOM" && e.name === "vitruvian.board.post",
          ),
        );
        assert.ok(postEvents.some((e) => e.type === "STATE_DELTA"));
      } finally {
        postAc.abort();
        await postSse.cancel();
      }
    } finally {
      await srv.close();
      rmSync(tmpDir, { recursive: true, force: true });
    }
  },
);

test(
  "POST /api/ag-ui/steer validates input, appends user post to flow JSONL, emits vitruvian.board.post on open SSE, and supports onSteer",
  { timeout: 5000 },
  async () => {
    const tmpDir = mkdtempSync(join(tmpdir(), "orch-agui-steer-"));
    const flowsDir = join(tmpDir, "flows");
    mkdirSync(flowsDir, { recursive: true });

    // 1. Returns 404 when no active flow exists
    const srvEmpty = await startTestServer({ flowsDir, agUiPollMs: 50 });
    try {
      const emptyRes = await fetch(`${srvEmpty.baseUrl}/api/ag-ui/steer`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ message: "Hello @wren" }),
      });
      assert.equal(emptyRes.status, 404);
    } finally {
      await srvEmpty.close();
    }

    // 2. Active flow steering + SSE emission + validation
    const t0 = 1_762_650_000_000;
    const flowFile = join(flowsDir, "conv-steer.jsonl");
    writeFileSync(
      flowFile,
      JSON.stringify({
        type: "plan",
        at: t0,
        title: "Steering Flow",
        tasks: [
          { title: "Build UI", specialist: "wren", tier: "build", after: [] },
        ],
      }) + "\n",
      "utf8",
    );

    const srv = await startTestServer({ flowsDir, agUiPollMs: 50 });
    try {
      // Validation errors
      const badEmpty = await fetch(`${srv.baseUrl}/api/ag-ui/steer`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ message: "   " }),
      });
      assert.equal(badEmpty.status, 400);

      const badLong = await fetch(`${srv.baseUrl}/api/ag-ui/steer`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ message: "x".repeat(4001) }),
      });
      assert.equal(badLong.status, 400);

      const badKind = await fetch(`${srv.baseUrl}/api/ag-ui/steer`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ message: "Focus on tests", kind: "invalid" }),
      });
      assert.equal(badKind.status, 400);

      const badOversize = await fetch(`${srv.baseUrl}/api/ag-ui/steer`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ message: "z".repeat(70_000) }),
      });
      assert.equal(badOversize.status, 413);

      // Open SSE stream, then steer
      const ac = new AbortController();
      const streamRes = await fetch(
        `${srv.baseUrl}/api/ag-ui/stream?cid=conv-steer`,
        { signal: ac.signal },
      );
      const sse = createSseReader(streamRes);
      try {
        await sse.pumpUntil((evts) =>
          evts.some((e) => e.type === "STATE_SNAPSHOT"),
        );

        const steerRes = await fetch(`${srv.baseUrl}/api/ag-ui/steer`, {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({
            cid: "conv-steer",
            to: ["wren"],
            message: "Prioritize unit tests first",
            kind: "question",
          }),
        });
        assert.equal(steerRes.status, 200);
        const steerJson = await steerRes.json();
        assert.equal(steerJson.ok, true);
        assert.equal(steerJson.post.from, "user");
        assert.equal(steerJson.post.text, "Prioritize unit tests first");
        assert.equal(steerJson.post.kind, "question");
        assert.deepEqual(steerJson.post.to, ["wren"]);
        assert.equal(steerJson.post.seq, 1);

        const jsonlLines = readFileSync(flowFile, "utf8").trim().split("\n");
        assert.equal(jsonlLines.length, 2);
        const persisted = JSON.parse(jsonlLines[1]);
        assert.equal(persisted.type, "post");
        assert.equal(persisted.from, "user");

        const events = await sse.pumpUntil((evts) =>
          evts.some(
            (e) => e.type === "CUSTOM" && e.name === "vitruvian.board.post",
          ),
        );
        const postEvent = events.find(
          (e) => e.type === "CUSTOM" && e.name === "vitruvian.board.post",
        );
        assert.equal(postEvent.value.from, "user");
        assert.equal(postEvent.value.text, "Prioritize unit tests first");
      } finally {
        ac.abort();
        await sse.cancel();
      }
    } finally {
      await srv.close();
    }

    // 3. options.onSteer hook overrides filesystem append
    const hookCalls = [];
    const srvHook = await startTestServer({
      flowsDir,
      onSteer: async (payload) => {
        hookCalls.push(payload);
        return {
          ok: true,
          post: { seq: 99, from: "user", text: payload.message },
        };
      },
    });
    try {
      const res = await fetch(`${srvHook.baseUrl}/api/ag-ui/steer`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          cid: "conv-steer",
          to: "@lead",
          message: "Pause after review",
          kind: "note",
        }),
      });
      assert.equal(res.status, 200);
      const body = await res.json();
      assert.equal(body.ok, true);
      assert.equal(body.post.seq, 99);
      assert.equal(hookCalls.length, 1);
      assert.deepEqual(hookCalls[0].to, ["lead"]);
      assert.equal(hookCalls[0].message, "Pause after review");
    } finally {
      await srvHook.close();
      rmSync(tmpDir, { recursive: true, force: true });
    }
  },
);

test("app.js standalone EventSource client applies STATE_SNAPSHOT and STATE_DELTA and falls back to /api/state on error", async () => {
  const html = readFileSync(join(HERE, "..", "index.html"), "utf8");
  const appJs = readFileSync(join(HERE, "..", "app.js"), "utf8");

  class FakeEl {
    constructor(tag) {
      this.tagName = String(tag).toUpperCase();
      this.id = "";
      this.className = "";
      this.hidden = false;
      this.children = [];
      this.attrs = new Map();
      this._text = "";
    }
    get textContent() {
      if (this.children.length === 0) return this._text;
      return (
        this._text +
        this.children
          .map((c) => (typeof c === "string" ? c : c.textContent))
          .join("")
      );
    }
    set textContent(v) {
      this.children = [];
      this._text = String(v ?? "");
    }
    setAttribute(k, v) {
      this.attrs.set(k, String(v));
      if (k === "id") this.id = String(v);
      if (k === "class") this.className = String(v);
      if (k === "hidden") this.hidden = true;
    }
    getAttribute(k) {
      return this.attrs.has(k) ? this.attrs.get(k) : null;
    }
    removeAttribute(k) {
      this.attrs.delete(k);
      if (k === "hidden") this.hidden = false;
    }
    append(...nodes) {
      for (const n of nodes) {
        if (n !== null && n !== undefined) {
          this.children.push(typeof n === "object" ? n : String(n));
        }
      }
    }
    replaceChildren(...nodes) {
      this.children = [];
      this._text = "";
      this.append(...nodes);
    }
    addEventListener() {}
  }

  const byId = new Map();
  for (const m of html.matchAll(/<([a-zA-Z0-9]+)\b([^>]*)>/g)) {
    const [, tag, rawAttrs] = m;
    const idMatch = /\bid="([^"]+)"/.exec(rawAttrs);
    if (!idMatch) continue;
    const el = new FakeEl(tag);
    el.id = idMatch[1];
    if (/\bhidden\b/.test(rawAttrs)) el.hidden = true;
    byId.set(el.id, el);
  }

  const createdSources = [];
  class FakeEventSource {
    constructor(url) {
      this.url = url;
      this.closed = false;
      this.onmessage = null;
      this.onerror = null;
      createdSources.push(this);
    }
    close() {
      this.closed = true;
    }
  }

  const fetchCalls = [];
  let fallbackState = {
    hasFlow: true,
    conversationId: "conv-ui",
    title: "Fallback Title",
    phase: "review",
    accepted: 1,
    totalTasks: 1,
    remaining: 0,
    taskBoard: [],
    runs: [],
    posts: [],
    channels: [{ name: "main", archived: false }],
    members: { active: [], standingBy: [], retired: [] },
    overview: { members: [], openQuestions: [], openDefects: [], stalls: [] },
    burnDown: { points: [], replans: [], ideal: [] },
    spend: {
      total: 0,
      byModel: {},
      lead: 0,
      workers: 0,
      unpriced: { runs: 0, tokens: 0 },
      delegated: { runs: 0, unpriced: 0, byModel: {} },
    },
    mentionGraph: { nodes: [], edges: [] },
    flow: {
      title: "Fallback Title",
      phase: "review",
      closedAt: null,
      posts: [],
      runs: [],
      tasks: [],
    },
  };

  const context = {
    URLSearchParams,
    encodeURIComponent,
    Math,
    Number,
    String,
    Boolean,
    Array,
    Object,
    Set,
    Map,
    setInterval: () => ({ unref() {} }),
    document: {
      getElementById: (id) => byId.get(id) || null,
      createElement: (tag) => new FakeEl(tag),
      createElementNS: (_ns, tag) => new FakeEl(tag),
    },
    window: {
      EventSource: FakeEventSource,
      sidecar: {
        standalone: true,
        conversationId: "conv-ui",
        fetch: async (url) => {
          fetchCalls.push(String(url));
          return {
            ok: true,
            status: 200,
            statusText: "OK",
            json: async () => fallbackState,
          };
        },
      },
      fetch: async () => ({ ok: true, json: async () => fallbackState }),
      addEventListener: () => {},
    },
  };

  vm.runInNewContext(appJs, context);
  assert.equal(createdSources.length, 1);
  assert.equal(createdSources[0].url, "/api/ag-ui/stream?cid=conv-ui");
  assert.equal(fetchCalls.length, 0);

  const snap = {
    ...fallbackState,
    title: "Initial SSE Title",
    phase: "plan",
    accepted: 0,
    remaining: 1,
    flow: { ...fallbackState.flow, title: "Initial SSE Title", phase: "plan" },
  };
  createdSources[0].onmessage({
    data: JSON.stringify({ type: "STATE_SNAPSHOT", snapshot: snap }),
  });
  assert.equal(byId.get("flow-title").textContent, "Initial SSE Title");
  assert.equal(byId.get("accepted-summary").textContent, "accepted 0 of 1");

  const nextSnap = {
    ...snap,
    title: "Patched SSE Title",
    phase: "delegate",
    accepted: 1,
    remaining: 0,
    flow: { ...snap.flow, title: "Patched SSE Title", phase: "delegate" },
  };
  createdSources[0].onmessage({
    data: JSON.stringify({
      type: "STATE_DELTA",
      delta: computeJsonPatch(snap, nextSnap),
    }),
  });
  assert.equal(byId.get("flow-title").textContent, "Patched SSE Title");
  assert.equal(byId.get("accepted-summary").textContent, "accepted 1 of 1");

  // On SSE error, closes EventSource and falls back to /api/state polling
  createdSources[0].onerror(new Error("stream lost"));
  assert.equal(createdSources[0].closed, true);
  await new Promise((r) => setTimeout(r, 10));
  assert.ok(fetchCalls.includes("/api/state?cid=conv-ui"));
  assert.equal(byId.get("flow-title").textContent, "Fallback Title");
});
