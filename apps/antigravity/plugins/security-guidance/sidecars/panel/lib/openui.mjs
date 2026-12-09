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
// security-guidance: /api/state payload as an OpenUI Lang v0.5 document.
// ---------------------------------------------------------------------------

function severityCell(f) {
  const sev = String(f.severity || "medium").toLowerCase();
  if (sev === "critical" || sev === "high") return `✗ ${sev}`;
  if (sev === "medium") return `• ${sev}`;
  return `✓ ${sev}`;
}

/**
 * Converts security-guidance's /api/state payload into an OpenUI Lang v0.5
 * document: a Card holding a Header, a Grid of four Kpis and a Table with one
 * row per active security finding.
 *
 * @param {Record<string, any> | null | undefined} state
 * @returns {string}
 */
export function toOpenUILang(state) {
  const s = state && typeof state === "object" ? state : {};
  const findings = asArray(s.findings).filter(
    (f) => f && typeof f === "object",
  );
  const suppressions = asArray(s.suppressions);
  const critical = findings.filter((f) => f.severity === "critical").length;
  const high = findings.filter((f) => f.severity === "high").length;
  const medium = findings.filter((f) => f.severity === "medium").length;

  const header = critical
    ? [`${critical} critical`, "danger"]
    : high
      ? [`${high} high`, "warning"]
      : findings.length
        ? [`${findings.length} open`, "warning"]
        : ["clean", "success"];

  const kpis = [
    call("Kpi", [
      "Active findings",
      findings.length,
      findings.length ? "awaiting remediation" : "no active findings",
      findings.length ? "danger" : "success",
    ]),
    call("Kpi", [
      "Critical / High",
      critical + high,
      `${critical} critical · ${high} high`,
      critical ? "danger" : high ? "warning" : "success",
    ]),
    call("Kpi", [
      "Medium",
      medium,
      medium ? "review recommended" : "none",
      medium ? "warning" : "neutral",
    ]),
    call("Kpi", [
      "Suppressed",
      suppressions.length,
      "ignored findings",
      "neutral",
    ]),
  ];

  const column = (title, cells) =>
    `Col(${openuiLiteral(title)}, ${list(cells.map(openuiLiteral), "    ")})`;
  const columns = [
    column(
      "Rule",
      findings.map((f) => String(f.ruleId ?? "?")),
    ),
    column(
      "Location",
      findings.map((f) => `${f.filePath ?? "?"}:${f.line ?? 1}`),
    ),
    column("Severity", findings.map(severityCell)),
    column(
      "CWE",
      findings.map((f) => String(f.cwe ?? "")),
    ),
  ];

  const version = s.version ? `v${s.version}` : "";
  return `# security-guidance state as OpenUI Lang v0.5
root = Card([
  ${call("Header", ["Security Guidance", version, header[0], header[1]])},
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
