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

import {
  asArray,
  asNumber,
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
// savvy-fleet: the panel's /api/state payload as an OpenUI Lang v0.5 document.
// ---------------------------------------------------------------------------

function formatAgentStatus(agent) {
  const status = String(agent?.status ?? "running").toLowerCase();
  if (status === "done" || status === "completed") return "✓ done";
  if (status === "failed" || status === "error") return "✗ failed";
  if (status === "planned") return "• planned";
  return "• running";
}

/**
 * Converts savvy-fleet's /api/state payload into an OpenUI Lang v0.5 document:
 * a Card holding a Header, a Grid of four Kpis and a Table with one row per
 * subagent or planned task.
 *
 * @param {Record<string, any> | null | undefined} state
 * @returns {string}
 */
export function toOpenUILang(state) {
  const s = state && typeof state === "object" ? state : {};
  const flow = s.flow && typeof s.flow === "object" ? s.flow : {};
  const subagents = asArray(s.subagents).filter(
    (a) => a && typeof a === "object",
  );
  const planned = asArray(s.planned).filter((p) => p && typeof p === "object");

  const running = subagents.filter(
    (a) => String(a.status ?? "running") === "running",
  ).length;
  const failed = subagents.filter(
    (a) => String(a.status ?? "") === "failed",
  ).length;
  const doneCount = subagents.filter(
    (a) => String(a.status ?? "") === "done",
  ).length;

  const phase = String(flow.phase ?? "plan");
  const isFinished = Boolean(flow.isFinished);
  const toolCalls = asNumber(s.toolCalls);
  const totalSteps = asNumber(s.totalSteps);
  const formattedCost = String(s.totals?.formattedCost ?? "$0.00");
  const formattedTokens = String(s.totals?.formattedTokens ?? "0");

  const headerStatus = failed
    ? [`${failed} failed`, "danger"]
    : running
      ? [`${running} running`, "info"]
      : isFinished || (subagents.length > 0 && planned.length === 0)
        ? ["complete", "success"]
        : ["idle", "neutral"];

  const rows = [
    ...subagents.map((a) => ({
      name: String(a.type ?? "self"),
      tier: String(a.tier ?? "other"),
      role: String(a.role ?? ""),
      status: formatAgentStatus(a),
    })),
    ...planned.map((p) => ({
      name: String(p.specialist ?? "planned"),
      tier: String(p.tier ?? "medium"),
      role: String(p.title ?? ""),
      status: "• planned",
    })),
  ];

  const kpis = [
    call("Kpi", [
      "Phase",
      isFinished ? "close" : phase,
      String(flow.title ?? "savvy-flow"),
      isFinished ? "success" : "purple",
    ]),
    call("Kpi", [
      "Subagents",
      subagents.length,
      `${running} running · ${doneCount} done · ${planned.length} planned`,
      running ? "info" : "neutral",
    ]),
    call("Kpi", [
      "Tool Calls",
      toolCalls,
      `${totalSteps} transcript steps`,
      toolCalls > 0 ? "success" : "neutral",
    ]),
    call("Kpi", [
      "Est. Cost",
      formattedCost,
      `${formattedTokens} tokens`,
      "info",
    ]),
  ];

  const column = (title, cells) =>
    `Col(${openuiLiteral(title)}, ${list(cells.map(openuiLiteral), "    ")})`;
  const columns = [
    column(
      "Subagent",
      rows.map((r) => r.name),
    ),
    column(
      "Tier",
      rows.map((r) => r.tier),
    ),
    column(
      "Role",
      rows.map((r) => r.role),
    ),
    column(
      "Status",
      rows.map((r) => r.status),
    ),
  ];

  const version = s.version ? `v${s.version}` : "";
  return `# savvy-fleet state as OpenUI Lang v0.5
root = Card([
  ${call("Header", ["Savvy Fleet", version, headerStatus[0], headerStatus[1]])},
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
