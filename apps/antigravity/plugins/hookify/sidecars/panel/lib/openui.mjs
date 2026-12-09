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
// hookify: the panel's /api/state payload as an OpenUI Lang v0.5 document.
// ---------------------------------------------------------------------------

function ruleStatus(rule) {
  if (rule.enabled === false) return "• disabled";
  const action = String(rule.action || "warn").toLowerCase();
  if (action === "block" || action === "deny") return "✗ blocking";
  if (action === "overwrite") return "• rewrite";
  return "✓ active";
}

/**
 * Converts hookify's /api/state payload into an OpenUI Lang v0.5 document:
 * a Card holding a Header, a Grid of four Kpis and a Table with one row per
 * configured rule.
 *
 * @param {Record<string, any> | null | undefined} state
 * @returns {string}
 */
export function toOpenUILang(state) {
  const s = state && typeof state === "object" ? state : {};
  const rules = asArray(s.rules).filter((r) => r && typeof r === "object");
  const events = asArray(s.events).filter((e) => e && typeof e === "object");
  const active = rules.filter((r) => r.enabled !== false);
  const blocked = events.filter((e) => e.decision === "deny").length;
  const warned = events.filter(
    (e) =>
      e.decision === "ask" ||
      e.decision === "force_ask" ||
      e.decision === "warn",
  ).length;
  const rewrites = events.filter((e) => e.decision === "overwrite").length;

  const header = blocked
    ? [`${blocked} blocked`, "danger"]
    : active.length
      ? [`${active.length} active`, "success"]
      : ["idle", "neutral"];

  const kpis = [
    call("Kpi", [
      "Active rules",
      active.length,
      `${rules.length} total configured`,
      active.length ? "success" : "neutral",
    ]),
    call("Kpi", [
      "Blocked calls",
      blocked,
      blocked ? "denied by guardrails" : "none blocked",
      blocked ? "danger" : "success",
    ]),
    call("Kpi", [
      "Warnings",
      warned,
      warned ? "prompted for confirmation" : "no warnings",
      warned ? "warning" : "neutral",
    ]),
    call("Kpi", [
      "Rewrites",
      rewrites,
      `${events.length} total hook events`,
      rewrites ? "info" : "neutral",
    ]),
  ];

  const column = (title, cells) =>
    `Col(${openuiLiteral(title)}, ${list(cells.map(openuiLiteral), "    ")})`;
  const columns = [
    column(
      "Rule",
      rules.map((r) => String(r.name ?? r.id ?? "?")),
    ),
    column(
      "Event",
      rules.map((r) => String(r.event ?? "PreToolUse")),
    ),
    column(
      "Action",
      rules.map((r) => String(r.action ?? "warn")),
    ),
    column("Status", rules.map(ruleStatus)),
  ];

  const version = s.version ? `v${s.version}` : "";
  return `# hookify state as OpenUI Lang v0.5
root = Card([
  ${call("Header", ["Hookify", version, header[0], header[1]])},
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
