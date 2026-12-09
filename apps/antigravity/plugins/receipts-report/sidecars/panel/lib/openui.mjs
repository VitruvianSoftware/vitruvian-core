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
// receipts-report: the panel's /api/state payload as an OpenUI Lang v0.5 document.
// ---------------------------------------------------------------------------

function projectStatus(proj) {
  const errors = asNumber(proj.errors);
  const truncated = asNumber(proj.truncatedSteps);
  if (errors > 0) return `✗ ${errors} error${errors === 1 ? "" : "s"}`;
  if (truncated > 0) return `• ${truncated} truncated`;
  return "✓ healthy";
}

/**
 * Converts receipts-report's /api/state payload into an OpenUI Lang v0.5 document:
 * a Card holding a Header, a Grid of four Kpis and a Table with one row per
 * project receipt.
 *
 * @param {Record<string, any> | null | undefined} state
 * @returns {string}
 */
export function toOpenUILang(state) {
  const s = state && typeof state === "object" ? state : {};
  const report = s.report && typeof s.report === "object" ? s.report : s;
  const projects = asArray(report.projects).filter(
    (p) => p && typeof p === "object",
  );
  const hotspots = asArray(s.hotspots ?? report.hotspots).filter(
    (h) => h && typeof h === "object",
  );
  const totals =
    report.totals && typeof report.totals === "object" ? report.totals : {};

  const conversations = asNumber(
    totals.conversations ??
      projects.reduce((acc, p) => acc + asNumber(p.conversations), 0),
  );
  const userPrompts = asNumber(
    totals.userPrompts ??
      projects.reduce((acc, p) => acc + asNumber(p.userPrompts), 0),
  );
  const plannerTurns = asNumber(
    totals.plannerTurns ??
      projects.reduce((acc, p) => acc + asNumber(p.plannerTurns), 0),
  );
  const toolCalls = asNumber(
    totals.toolCalls ??
      projects.reduce((acc, p) => acc + asNumber(p.toolCalls), 0),
  );
  const subagents = asNumber(
    totals.subagents ??
      projects.reduce((acc, p) => acc + asNumber(p.subagents), 0),
  );
  const commits = asNumber(
    totals.commits ?? projects.reduce((acc, p) => acc + asNumber(p.commits), 0),
  );
  const prs = asNumber(
    totals.prs ?? projects.reduce((acc, p) => acc + asNumber(p.prs), 0),
  );
  const truncatedSteps = asNumber(
    totals.truncatedSteps ??
      projects.reduce((acc, p) => acc + asNumber(p.truncatedSteps), 0),
  );
  const errors = asNumber(
    totals.errors ?? projects.reduce((acc, p) => acc + asNumber(p.errors), 0),
  );

  const header = hotspots.length
    ? [
        `${hotspots.length} hotspot${hotspots.length === 1 ? "" : "s"}`,
        "warning",
      ]
    : projects.length
      ? [
          `${projects.length} project${projects.length === 1 ? "" : "s"}`,
          "success",
        ]
      : ["idle", "neutral"];

  const shippedTotal = commits + prs;
  const kpis = [
    call("Kpi", [
      "Sessions",
      conversations,
      `${projects.length} projects · ${userPrompts} prompts`,
      "info",
    ]),
    call("Kpi", [
      "Tool Calls",
      toolCalls,
      `${plannerTurns} turns · ${subagents} subagents`,
      "info",
    ]),
    call("Kpi", [
      "Shipped",
      shippedTotal,
      `${commits} commits · ${prs} PRs`,
      shippedTotal > 0 ? "success" : "neutral",
    ]),
    call("Kpi", [
      "Hotspots",
      hotspots.length,
      `${truncatedSteps} truncated · ${errors} errors`,
      hotspots.length > 0 ? "warning" : "success",
    ]),
  ];

  const column = (title, cells) =>
    `Col(${openuiLiteral(title)}, ${list(cells.map(openuiLiteral), "    ")})`;
  const columns = [
    column(
      "Project",
      projects.map((p) => String(p.project ?? "unknown")),
    ),
    column(
      "Sessions",
      projects.map(
        (p) =>
          `${asNumber(p.conversations)} conv · ${asNumber(p.userPrompts)} prompts`,
      ),
    ),
    column(
      "Tools & Turns",
      projects.map(
        (p) =>
          `${asNumber(p.toolCalls)} tools · ${asNumber(p.plannerTurns)} turns`,
      ),
    ),
    column(
      "Shipped",
      projects.map(
        (p) => `${asNumber(p.commits)} commits · ${asNumber(p.prs)} PRs`,
      ),
    ),
    column("Status", projects.map(projectStatus)),
  ];

  const version = s.version ? `v${s.version}` : "";
  return `# receipts-report state as OpenUI Lang v0.5
root = Card([
  ${call("Header", ["Receipts Report", version, header[0], header[1]])},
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
