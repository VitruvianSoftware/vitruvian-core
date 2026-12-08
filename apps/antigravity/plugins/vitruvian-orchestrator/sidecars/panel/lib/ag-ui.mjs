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

// Zero-dependency AG-UI (Agent–User Interaction) event emitter, RFC 6902
// JSON Patch diff/apply utilities, and A2UI v0.9 summary surface builder for
// the vitruvian-orchestrator sidecar panel.

export const AGUI_PROTOCOL_VERSION = "0.1";
export const A2UI_PROTOCOL_VERSION = "v0.9";
export const A2UI_BASIC_CATALOG_ID =
  "https://a2ui.org/specification/v0_9/catalogs/basic/catalog.json";

const FORBIDDEN_POINTER_KEYS = new Set([
  "__proto__",
  "constructor",
  "prototype",
]);

function isPlainObject(val) {
  return Boolean(val) && typeof val === "object" && !Array.isArray(val);
}

function escapePointerSegment(segment) {
  return String(segment).replace(/~/g, "~0").replace(/\//g, "~1");
}

function unescapePointerSegment(segment) {
  return String(segment).replace(/~1/g, "/").replace(/~0/g, "~");
}

function setOwnProperty(obj, key, value) {
  if (key === "__proto__") {
    Object.defineProperty(obj, key, {
      value,
      enumerable: true,
      writable: true,
      configurable: true,
    });
  } else {
    obj[key] = value;
  }
}

/**
 * Deep-clones a JSON-serializable value safely without prototype pollution.
 *
 * @param {unknown} value
 * @returns {any}
 */
function cloneJsonValue(value) {
  if (value === null || value === undefined) return null;
  if (typeof value === "number") {
    return Number.isFinite(value) ? value : null;
  }
  if (typeof value !== "object") return value;
  if (Array.isArray(value)) {
    return value.map((item) => cloneJsonValue(item));
  }
  const out = {};
  for (const key of Object.keys(value)) {
    const entry = value[key];
    if (entry === undefined) continue;
    setOwnProperty(out, key, cloneJsonValue(entry));
  }
  return out;
}

function parseJsonPointer(pointer) {
  if (typeof pointer !== "string") {
    throw new Error("JSON Pointer path must be a string");
  }
  if (pointer === "") return [];
  if (!pointer.startsWith("/")) {
    throw new Error(`Invalid JSON Pointer path: "${pointer}"`);
  }
  return pointer.slice(1).split("/").map(unescapePointerSegment);
}

function parseArrayIndex(token, length, allowDash = false) {
  if (allowDash && token === "-") return length;
  if (!/^(0|[1-9][0-9]*)$/.test(token)) {
    throw new Error(`Invalid array index "${token}"`);
  }
  return Number(token);
}

/**
 * Computes a deterministic RFC 6902 JSON Patch (`add`, `replace`, `remove`)
 * transforming `prev` into `next`.
 *
 * @param {unknown} prev
 * @param {unknown} next
 * @param {string} [basePath]
 * @returns {Array<{ op: "add" | "replace" | "remove", path: string, value?: any }>}
 */
export function computeJsonPatch(prev, next, basePath = "") {
  if (Object.is(prev, next)) {
    return [];
  }

  const prevIsArr = Array.isArray(prev);
  const nextIsArr = Array.isArray(next);

  if (prevIsArr && nextIsArr) {
    /** @type {Array<{ op: "add" | "replace" | "remove", path: string, value?: any }>} */
    const ops = [];
    const minLen = Math.min(prev.length, next.length);
    for (let i = 0; i < minLen; i += 1) {
      const childOps = computeJsonPatch(prev[i], next[i], `${basePath}/${i}`);
      for (const op of childOps) ops.push(op);
    }
    if (next.length > prev.length) {
      for (let i = prev.length; i < next.length; i += 1) {
        ops.push({
          op: "add",
          path: `${basePath}/${i}`,
          value: cloneJsonValue(next[i]),
        });
      }
    } else if (prev.length > next.length) {
      // Remove from highest index downward so indices remain valid sequentially.
      for (let i = prev.length - 1; i >= next.length; i -= 1) {
        ops.push({
          op: "remove",
          path: `${basePath}/${i}`,
        });
      }
    }
    return ops;
  }

  if (isPlainObject(prev) && isPlainObject(next)) {
    /** @type {Array<{ op: "add" | "replace" | "remove", path: string, value?: any }>} */
    const ops = [];
    const keySet = new Set();
    for (const k of Object.keys(prev)) {
      if (prev[k] !== undefined) keySet.add(k);
    }
    for (const k of Object.keys(next)) {
      if (next[k] !== undefined) keySet.add(k);
    }
    const keys = Array.from(keySet).sort();
    for (const key of keys) {
      const hasPrev =
        Object.prototype.hasOwnProperty.call(prev, key) &&
        prev[key] !== undefined;
      const hasNext =
        Object.prototype.hasOwnProperty.call(next, key) &&
        next[key] !== undefined;
      const childPath = `${basePath}/${escapePointerSegment(key)}`;
      if (!hasPrev && hasNext) {
        ops.push({
          op: "add",
          path: childPath,
          value: cloneJsonValue(next[key]),
        });
      } else if (hasPrev && !hasNext) {
        ops.push({
          op: "remove",
          path: childPath,
        });
      } else if (hasPrev && hasNext) {
        const childOps = computeJsonPatch(prev[key], next[key], childPath);
        for (const op of childOps) ops.push(op);
      }
    }
    return ops;
  }

  return [
    {
      op: "replace",
      path: basePath,
      value: cloneJsonValue(next),
    },
  ];
}

function getValueAtPointer(doc, pointer) {
  const tokens = parseJsonPointer(pointer);
  let cur = doc;
  for (const token of tokens) {
    if (Array.isArray(cur)) {
      const idx = parseArrayIndex(token, cur.length, false);
      if (idx >= cur.length) {
        throw new Error(`Array index out of bounds at "${pointer}"`);
      }
      cur = cur[idx];
    } else if (isPlainObject(cur)) {
      if (!Object.prototype.hasOwnProperty.call(cur, token)) {
        throw new Error(`Missing object key "${token}" at "${pointer}"`);
      }
      cur = cur[token];
    } else {
      throw new Error(`Cannot traverse non-container at "${pointer}"`);
    }
  }
  return cur;
}

function resolveParent(doc, tokens, fullPath) {
  let cur = doc;
  for (let i = 0; i < tokens.length - 1; i += 1) {
    const token = tokens[i];
    if (Array.isArray(cur)) {
      const idx = parseArrayIndex(token, cur.length, false);
      if (idx >= cur.length) {
        throw new Error(`Array index out of bounds in path "${fullPath}"`);
      }
      cur = cur[idx];
    } else if (isPlainObject(cur)) {
      if (
        FORBIDDEN_POINTER_KEYS.has(token) &&
        !Object.prototype.hasOwnProperty.call(cur, token)
      ) {
        throw new Error(`Missing key "${token}" in path "${fullPath}"`);
      }
      if (!Object.prototype.hasOwnProperty.call(cur, token)) {
        throw new Error(`Missing key "${token}" in path "${fullPath}"`);
      }
      cur = cur[token];
    } else {
      throw new Error(`Cannot traverse non-container in path "${fullPath}"`);
    }
  }
  return cur;
}

function applySingleOp(doc, op) {
  if (!op || typeof op !== "object") {
    throw new Error("Patch operation must be an object");
  }
  const tokens = parseJsonPointer(op.path);

  if (tokens.length === 0) {
    if (op.op === "add" || op.op === "replace") {
      return cloneJsonValue(op.value);
    }
    if (op.op === "remove") {
      return null;
    }
    if (op.op === "test") {
      if (!deepJsonEqual(doc, op.value)) {
        throw new Error('JSON Patch "test" failed at root');
      }
      return doc;
    }
    if (op.op === "copy" || op.op === "move") {
      return cloneJsonValue(getValueAtPointer(doc, op.from));
    }
    throw new Error(`Unsupported JSON Patch op "${op.op}"`);
  }

  const lastToken = tokens[tokens.length - 1];
  const parent = resolveParent(doc, tokens, op.path);

  switch (op.op) {
    case "add": {
      const val = cloneJsonValue(op.value);
      if (Array.isArray(parent)) {
        const idx = parseArrayIndex(lastToken, parent.length, true);
        if (idx > parent.length) {
          throw new Error(`Array index out of bounds for add: "${op.path}"`);
        }
        parent.splice(idx, 0, val);
      } else if (isPlainObject(parent)) {
        setOwnProperty(parent, lastToken, val);
      } else {
        throw new Error(`Cannot add to non-container at "${op.path}"`);
      }
      return doc;
    }

    case "replace": {
      const val = cloneJsonValue(op.value);
      if (Array.isArray(parent)) {
        const idx = parseArrayIndex(lastToken, parent.length, false);
        if (idx >= parent.length) {
          throw new Error(
            `Array index out of bounds for replace: "${op.path}"`,
          );
        }
        parent[idx] = val;
      } else if (isPlainObject(parent)) {
        if (!Object.prototype.hasOwnProperty.call(parent, lastToken)) {
          throw new Error(`Cannot replace missing key at "${op.path}"`);
        }
        setOwnProperty(parent, lastToken, val);
      } else {
        throw new Error(`Cannot replace on non-container at "${op.path}"`);
      }
      return doc;
    }

    case "remove": {
      if (Array.isArray(parent)) {
        const idx = parseArrayIndex(lastToken, parent.length, false);
        if (idx >= parent.length) {
          throw new Error(`Array index out of bounds for remove: "${op.path}"`);
        }
        parent.splice(idx, 1);
      } else if (isPlainObject(parent)) {
        if (!Object.prototype.hasOwnProperty.call(parent, lastToken)) {
          throw new Error(`Cannot remove missing key at "${op.path}"`);
        }
        delete parent[lastToken];
      } else {
        throw new Error(`Cannot remove from non-container at "${op.path}"`);
      }
      return doc;
    }

    case "copy": {
      const val = getValueAtPointer(doc, op.from);
      return applySingleOp(doc, { op: "add", path: op.path, value: val });
    }

    case "move": {
      if (op.from === op.path) return doc;
      if (op.path.startsWith(`${op.from}/`)) {
        throw new Error(
          `Cannot move "${op.from}" into its own child "${op.path}"`,
        );
      }
      const val = getValueAtPointer(doc, op.from);
      const afterRemove = applySingleOp(doc, { op: "remove", path: op.from });
      return applySingleOp(afterRemove, {
        op: "add",
        path: op.path,
        value: val,
      });
    }

    case "test": {
      const actual = getValueAtPointer(doc, op.path);
      if (!deepJsonEqual(actual, op.value)) {
        throw new Error(`JSON Patch "test" failed at "${op.path}"`);
      }
      return doc;
    }

    default:
      throw new Error(`Unsupported JSON Patch op "${op.op}"`);
  }
}

function deepJsonEqual(a, b) {
  if (Object.is(a, b)) return true;
  if (a === null || b === null || typeof a !== typeof b) return false;
  if (typeof a !== "object") return false;
  if (Array.isArray(a) !== Array.isArray(b)) return false;
  if (Array.isArray(a)) {
    if (a.length !== b.length) return false;
    for (let i = 0; i < a.length; i += 1) {
      if (!deepJsonEqual(a[i], b[i])) return false;
    }
    return true;
  }
  const aKeys = Object.keys(a).filter((k) => a[k] !== undefined);
  const bKeys = Object.keys(b).filter((k) => b[k] !== undefined);
  if (aKeys.length !== bKeys.length) return false;
  for (const k of aKeys) {
    if (
      !Object.prototype.hasOwnProperty.call(b, k) ||
      !deepJsonEqual(a[k], b[k])
    ) {
      return false;
    }
  }
  return true;
}

/**
 * Applies an RFC 6902 JSON Patch sequence to a cloned copy of `target`.
 *
 * @param {unknown} target
 * @param {Array<Record<string, any>>} ops
 * @returns {any}
 */
export function applyJsonPatch(target, ops = []) {
  if (!Array.isArray(ops)) {
    throw new Error("JSON Patch ops must be an array");
  }
  let doc = cloneJsonValue(target);
  for (const op of ops) {
    doc = applySingleOp(doc, op);
  }
  return doc;
}

/**
 * Formats an AG-UI event object as an SSE `data:` frame.
 *
 * @param {Record<string, any>} event
 * @returns {string}
 */
export function formatSseEvent(event) {
  return `data: ${JSON.stringify(event)}\n\n`;
}

function isFlowFinished(state) {
  const flow = state?.flow;
  if (!flow || typeof flow !== "object") return false;
  if (flow.finished === true) return true;
  return flow.closedAt !== null && flow.closedAt !== undefined;
}

function formatSpendUsd(amount) {
  const val = Number(amount ?? 0) || 0;
  return `$${val < 10 ? val.toFixed(2) : val.toFixed(1)}`;
}

function extractSummaryMetrics(state) {
  const hasFlow = Boolean(state?.hasFlow && state?.flow);
  const conversationId = String(state?.conversationId ?? "");
  const title = String(state?.title ?? state?.flow?.title ?? "");
  const phase = String(state?.phase ?? state?.flow?.phase ?? "plan");
  const totalTasks =
    Number(state?.totalTasks ?? state?.flow?.tasks?.length ?? 0) || 0;
  const remaining = Number(state?.remaining ?? 0) || 0;
  const accepted =
    typeof state?.accepted === "number"
      ? state.accepted
      : Math.max(0, totalTasks - remaining);
  const spendTotal = Number(state?.spend?.total ?? 0) || 0;
  const unpricedTokens = Number(state?.spend?.unpriced?.tokens ?? 0) || 0;
  const stalledRuns = (Array.isArray(state?.stalls) ? state.stalls : [])
    .filter((s) => s && s.state === "stalled")
    .map((s) => ({
      id: String(s.id ?? ""),
      agent: String(s.agent ?? ""),
      idleMs: Number(s.idleMs ?? 0) || 0,
      lastActivityAt: Number(s.lastActivityAt ?? 0) || 0,
    }));
  const finished = isFlowFinished(state);

  return {
    hasFlow,
    conversationId,
    title,
    phase,
    accepted,
    totalTasks,
    remaining,
    spendTotal,
    unpricedTokens,
    stalledRuns,
    stalledCount: stalledRuns.length,
    finished,
  };
}

function summaryMetricsKey(state) {
  const m = extractSummaryMetrics(state);
  return JSON.stringify({
    hasFlow: m.hasFlow,
    conversationId: m.conversationId,
    title: m.title,
    phase: m.phase,
    accepted: m.accepted,
    totalTasks: m.totalTasks,
    remaining: m.remaining,
    spendTotal: m.spendTotal,
    unpricedTokens: m.unpricedTokens,
    stalledIds: m.stalledRuns.map((s) => `${s.id}:${s.lastActivityAt}`),
    finished: m.finished,
  });
}

/**
 * Builds a compact A2UI v0.9 surface payload summarizing phase, task progress,
 * spend, and stalled runs for AG-UI <-> A2UI handshakes over `CUSTOM` events.
 *
 * @param {Record<string, any> | null | undefined} state
 */
export function buildA2uiFlowSummarySurface(state) {
  const m = extractSummaryMetrics(state);
  const surfaceId = `orchestrator-flow-${m.conversationId || "local"}`;
  const phaseLabel = m.finished ? `${m.phase} (closed)` : m.phase;
  const progressText = m.hasFlow
    ? `${m.accepted} / ${m.totalTasks} accepted (${m.remaining} remaining)`
    : "No active flow";
  const spendText =
    m.spendTotal === 0 && m.unpricedTokens > 0
      ? `${formatSpendUsd(0)} (${m.unpricedTokens} unpriced tokens)`
      : formatSpendUsd(m.spendTotal);
  const stallsText =
    m.stalledCount > 0
      ? `${m.stalledCount} stalled (${m.stalledRuns.map((s) => s.agent || s.id).join(", ")})`
      : "0 stalled";

  const dataModel = {
    hasFlow: m.hasFlow,
    title: m.title || "Orchestrator Flow",
    phase: phaseLabel,
    progress: {
      accepted: m.accepted,
      total: m.totalTasks,
      remaining: m.remaining,
      label: progressText,
    },
    spend: {
      totalUsd: m.spendTotal,
      unpricedTokens: m.unpricedTokens,
      label: spendText,
    },
    stalls: {
      count: m.stalledCount,
      runs: m.stalledRuns,
      label: stallsText,
    },
    finished: m.finished,
  };

  return {
    version: A2UI_PROTOCOL_VERSION,
    surfaceId,
    catalogId: A2UI_BASIC_CATALOG_ID,
    messages: [
      {
        version: A2UI_PROTOCOL_VERSION,
        createSurface: {
          surfaceId,
          catalogId: A2UI_BASIC_CATALOG_ID,
        },
      },
      {
        version: A2UI_PROTOCOL_VERSION,
        updateDataModel: {
          surfaceId,
          path: "/",
          value: dataModel,
        },
      },
      {
        version: A2UI_PROTOCOL_VERSION,
        updateComponents: {
          surfaceId,
          components: [
            {
              id: "title",
              component: "Text",
              text: { path: "/title" },
            },
            {
              id: "phase",
              component: "Text",
              text: `Phase: ${phaseLabel}`,
              variant: "caption",
            },
            {
              id: "progress",
              component: "Text",
              text: `Tasks: ${progressText}`,
            },
            {
              id: "spend",
              component: "Text",
              text: `Spend: ${spendText}`,
            },
            {
              id: "stalls",
              component: "Text",
              text: `Stalls: ${stallsText}`,
            },
            {
              id: "summary_column",
              component: "Column",
              children: ["title", "phase", "progress", "spend", "stalls"],
            },
            {
              id: "root",
              component: "Card",
              child: "summary_column",
            },
          ],
        },
      },
    ],
  };
}

function resolveTimestamp(now, ...states) {
  if (typeof now === "number" && Number.isFinite(now)) return now;
  for (const s of states) {
    if (typeof s?.now === "number" && Number.isFinite(s.now)) return s.now;
  }
  return Date.now();
}

function resolveIds(state, opts = {}) {
  const threadId = String(
    opts.threadId || state?.conversationId || "orchestrator",
  );
  const runId = String(opts.runId || `run-${threadId}`);
  return { threadId, runId };
}

/**
 * Builds the initial AG-UI event sequence when a stream/run starts:
 * `RUN_STARTED`, `STEP_STARTED`, `STATE_SNAPSHOT`, and `CUSTOM` (`vitruvian.a2ui.surface`).
 *
 * @param {Record<string, any> | null | undefined} state
 * @param {{ threadId?: string, runId?: string, now?: number }} [opts]
 * @returns {Array<Record<string, any>>}
 */
export function buildAgUiInitialEvents(state, opts = {}) {
  const timestamp = resolveTimestamp(opts.now, state);
  const { threadId, runId } = resolveIds(state, opts);
  const phase = String(state?.phase || state?.flow?.phase || "plan");

  return [
    {
      type: "RUN_STARTED",
      protocolVersion: AGUI_PROTOCOL_VERSION,
      threadId,
      runId,
      timestamp,
    },
    {
      type: "STEP_STARTED",
      stepName: phase,
      timestamp,
    },
    {
      type: "STATE_SNAPSHOT",
      snapshot: cloneJsonValue(state),
      timestamp,
    },
    {
      type: "CUSTOM",
      name: "vitruvian.a2ui.surface",
      value: buildA2uiFlowSummarySurface(state),
      timestamp,
    },
  ];
}

function extractPosts(state) {
  if (Array.isArray(state?.posts)) return state.posts;
  if (Array.isArray(state?.flow?.posts)) return state.flow.posts;
  return [];
}

/**
 * Builds AG-UI transition events between `prevState` and `nextState`:
 * - `STEP_FINISHED` + `STEP_STARTED` on phase change
 * - `STATE_DELTA` when RFC 6902 patch ops are non-empty
 * - `CUSTOM` (`vitruvian.board.post`) for each new board post
 * - `CUSTOM` (`vitruvian.stall.detected`) for newly stalled runs
 * - `CUSTOM` (`vitruvian.a2ui.surface`) when summary metrics change
 * - `RUN_FINISHED` when `flow.finished` (or `flow.closedAt`) transitions `false -> true`
 *
 * @param {Record<string, any> | null | undefined} prevState
 * @param {Record<string, any> | null | undefined} nextState
 * @param {{ threadId?: string, runId?: string, now?: number }} [opts]
 * @returns {Array<Record<string, any>>}
 */
export function buildAgUiTransitionEvents(prevState, nextState, opts = {}) {
  const timestamp = resolveTimestamp(opts.now, nextState, prevState);
  const { threadId, runId } = resolveIds(nextState ?? prevState, opts);
  /** @type {Array<Record<string, any>>} */
  const events = [];

  const prevPhase = String(
    prevState?.phase || prevState?.flow?.phase || "plan",
  );
  const nextPhase = String(
    nextState?.phase || nextState?.flow?.phase || "plan",
  );
  if (prevPhase !== nextPhase) {
    events.push({
      type: "STEP_FINISHED",
      stepName: prevPhase,
      timestamp,
    });
    events.push({
      type: "STEP_STARTED",
      stepName: nextPhase,
      timestamp,
    });
  }

  const ops = computeJsonPatch(prevState, nextState);
  if (ops.length > 0) {
    events.push({
      type: "STATE_DELTA",
      delta: ops,
      timestamp,
    });
  }

  const prevPosts = extractPosts(prevState);
  const nextPosts = extractPosts(nextState);
  const sameConversation =
    String(prevState?.conversationId ?? "") ===
    String(nextState?.conversationId ?? "");
  const prevPostSeqs = sameConversation
    ? new Set(prevPosts.map((p) => p?.seq))
    : new Set();
  for (const post of nextPosts) {
    if (!post || typeof post !== "object") continue;
    if (!prevPostSeqs.has(post.seq)) {
      events.push({
        type: "CUSTOM",
        name: "vitruvian.board.post",
        value: cloneJsonValue(post),
        timestamp,
      });
    }
  }

  const prevStalledKeys = new Set(
    (Array.isArray(prevState?.stalls) ? prevState.stalls : [])
      .filter((s) => s && s.state === "stalled")
      .map((s) => `${s.id}:${s.lastActivityAt}`),
  );
  const nextStalls = Array.isArray(nextState?.stalls) ? nextState.stalls : [];
  for (const row of nextStalls) {
    if (!row || row.state !== "stalled") continue;
    const key = `${row.id}:${row.lastActivityAt}`;
    if (!prevStalledKeys.has(key)) {
      events.push({
        type: "CUSTOM",
        name: "vitruvian.stall.detected",
        value: cloneJsonValue(row),
        timestamp,
      });
    }
  }

  if (summaryMetricsKey(prevState) !== summaryMetricsKey(nextState)) {
    events.push({
      type: "CUSTOM",
      name: "vitruvian.a2ui.surface",
      value: buildA2uiFlowSummarySurface(nextState),
      timestamp,
    });
  }

  if (!isFlowFinished(prevState) && isFlowFinished(nextState)) {
    events.push({
      type: "RUN_FINISHED",
      threadId,
      runId,
      timestamp,
    });
  }

  return events;
}

/**
 * Compares two panel states while ignoring wall-clock-only fields (`now`,
 * `elapsedMs`, `idleMs`) so SSE polling does not emit no-op deltas on idle ticks.
 *
 * @param {Record<string, any> | null | undefined} prevState
 * @param {Record<string, any> | null | undefined} nextState
 * @returns {boolean}
 */
export function hasMeaningfulStateChange(prevState, nextState) {
  const normalize = (s) => {
    if (!s || typeof s !== "object") return s ?? null;
    const cloned = cloneJsonValue(s);
    delete cloned.now;
    if (Array.isArray(cloned.runs)) {
      cloned.runs = cloned.runs.map((r) => {
        if (!r || typeof r !== "object") return r;
        const copy = { ...r };
        delete copy.elapsedMs;
        delete copy.idleMs;
        return copy;
      });
    }
    if (Array.isArray(cloned.stalls)) {
      cloned.stalls = cloned.stalls.map((row) => {
        if (!row || typeof row !== "object") return row;
        const copy = { ...row };
        delete copy.idleMs;
        return copy;
      });
    }
    if (cloned.overview && Array.isArray(cloned.overview.stalls)) {
      cloned.overview.stalls = cloned.overview.stalls.map((row) => {
        if (!row || typeof row !== "object") return row;
        const copy = { ...row };
        delete copy.idleMs;
        return copy;
      });
    }
    return cloned;
  };
  return !deepJsonEqual(normalize(prevState), normalize(nextState));
}
