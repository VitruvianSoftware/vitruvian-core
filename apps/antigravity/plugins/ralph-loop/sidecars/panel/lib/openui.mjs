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

import { summariseLoops } from "./core.mjs";
import {
  call,
  compileToHtml,
  escapeHtml,
  list,
  openuiLiteral,
  parseOpenUILang,
  renderNodeToHtml,
  renderOpenUIFragment,
  resolveDataPath,
} from "./openui-runtime.mjs";

export {
  compileToHtml,
  escapeHtml,
  openuiLiteral,
  parseOpenUILang,
  renderNodeToHtml,
  renderOpenUIFragment,
  resolveDataPath,
};

// ---------------------------------------------------------------------------
// ralph-loop: the panel's /api/state payload as an OpenUI Lang v0.5 document.
// ---------------------------------------------------------------------------

function loopStatusText(loop) {
  if (loop.active) return "• running";
  switch (loop.status) {
    case "completed":
      return "✓ completed";
    case "max_iterations":
      return "✗ max iterations";
    case "cancelled":
      return "cancelled";
    default:
      return String(loop.status ?? "idle");
  }
}

/**
 * Converts ralph-loop's /api/state payload into an OpenUI Lang v0.5 document:
 * a Card holding a Header, a Grid of four Kpis and a Table with one row per
 * loop state.
 *
 * @param {Record<string, any> | null | undefined} state
 * @returns {string}
 */
export function toOpenUILang(state) {
  const s = state && typeof state === "object" ? state : {};
  const summary = summariseLoops(s.loops);
  const items = summary.items;

  const header = summary.activeCount
    ? [`${summary.activeCount} running`, "info"]
    : summary.maxedCount
      ? [`${summary.maxedCount} max reached`, "warning"]
      : summary.completedCount
        ? [`${summary.completedCount} completed`, "success"]
        : ["idle", "neutral"];

  const kpis = [
    call("Kpi", [
      "Active Loops",
      summary.activeCount,
      `${summary.total} total`,
      summary.activeCount ? "info" : "neutral",
    ]),
    call("Kpi", [
      "Completed",
      summary.completedCount,
      "promise matched",
      summary.completedCount ? "success" : "neutral",
    ]),
    call("Kpi", [
      "Max Reached",
      summary.maxedCount,
      `${summary.cancelledCount} cancelled`,
      summary.maxedCount ? "warning" : "neutral",
    ]),
    call("Kpi", [
      "Iterations",
      summary.totalIterations,
      "across all loops",
      "info",
    ]),
  ];

  const column = (title, cells) =>
    `Col(${openuiLiteral(title)}, ${list(cells.map(openuiLiteral), "    ")})`;

  const columns = [
    column(
      "Conversation",
      items.map((l) => String(l.conversationId ?? "?")),
    ),
    column("Status", items.map(loopStatusText)),
    column(
      "Progress",
      items.map(
        (l) => `${Number(l.iteration) || 0}/${Number(l.maxIterations) || 10}`,
      ),
    ),
    column(
      "Promise",
      items.map((l) => String(l.completionPromise || "DONE")),
    ),
  ];

  const version = s.version ? `v${s.version}` : "";
  return `# ralph-loop state as OpenUI Lang v0.5
root = Card([
  ${call("Header", ["Ralph Loop", version, header[0], header[1]])},
  Grid(4, ${list(kpis, "  ")}),
  Table(${list(columns, "  ")})
])
`;
}

if (typeof window !== "undefined") {
  window.OpenUI = {
    parseOpenUILang,
    renderNodeToHtml,
    renderOpenUIFragment,
    compileToHtml,
    toOpenUILang,
  };
}
