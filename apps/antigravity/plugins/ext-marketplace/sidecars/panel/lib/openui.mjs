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
// ext-marketplace: the panel's /api/state payload as an OpenUI Lang v0.5 doc.
// ---------------------------------------------------------------------------

function formatPluginStatus(p) {
  if (p.updateAvailable) return "• update available";
  if (p.enabled) return "✓ enabled";
  if (p.installed) return "• disabled";
  return "available";
}

function formatCapabilities(p) {
  const parts = [];
  if (p.hasSidecarUi) parts.push("sidecar");
  const skillsCount = asArray(p.skills).length;
  if (skillsCount > 0)
    parts.push(`${skillsCount} skill${skillsCount > 1 ? "s" : ""}`);
  const hooksCount = asArray(p.hooks).length;
  if (hooksCount > 0)
    parts.push(`${hooksCount} hook${hooksCount > 1 ? "s" : ""}`);
  const rulesCount = asArray(p.rules).length;
  if (rulesCount > 0)
    parts.push(`${rulesCount} rule${rulesCount > 1 ? "s" : ""}`);
  return parts.join(" · ") || "plugin";
}

/**
 * Converts ext-marketplace's /api/state payload into an OpenUI Lang v0.5 document:
 * a Card holding a Header, a Grid of four Kpis and a Table with one row per
 * marketplace or installed extension.
 *
 * @param {Record<string, any> | null | undefined} state
 * @returns {string}
 */
export function toOpenUILang(state) {
  const s = state && typeof state === "object" ? state : {};
  const plugins = asArray(s.plugins).filter((p) => p && typeof p === "object");
  const installed = plugins.filter((p) => p.installed).length;
  const enabled = plugins.filter((p) => p.enabled).length;
  const sidecarUis = plugins.filter((p) => p.hasSidecarUi).length;
  const updates = plugins.filter((p) => p.updateAvailable).length;

  const headerStatus = updates
    ? [`${updates} update available`, "warning"]
    : enabled
      ? [`${enabled} enabled`, "success"]
      : plugins.length
        ? [`${plugins.length} listed`, "info"]
        : ["idle", "neutral"];

  const kpis = [
    call("Kpi", [
      "Catalog",
      plugins.length,
      "Vitruvian & official plugins",
      "info",
    ]),
    call("Kpi", [
      "Installed",
      installed,
      `${plugins.length - installed} available to install`,
      installed > 0 ? "info" : "neutral",
    ]),
    call("Kpi", [
      "Enabled",
      enabled,
      `${Math.max(0, installed - enabled)} disabled`,
      enabled > 0 ? "success" : "neutral",
    ]),
    call("Kpi", [
      "Sidecar UIs",
      sidecarUis,
      updates ? `${updates} update available` : "auxiliary panes",
      updates ? "warning" : "purple",
    ]),
  ];

  const column = (title, cells) =>
    `Col(${openuiLiteral(title)}, ${list(cells.map(openuiLiteral), "    ")})`;
  const columns = [
    column(
      "Extension",
      plugins.map((p) => String(p.id ?? p.name ?? "?")),
    ),
    column(
      "Category",
      plugins.map((p) => String(p.category ?? "")),
    ),
    column("Capabilities", plugins.map(formatCapabilities)),
    column("Status", plugins.map(formatPluginStatus)),
  ];

  const version = s.version ? `v${s.version}` : "";
  return `# ext-marketplace state as OpenUI Lang v0.5
root = Card([
  ${call("Header", ["Extensions Marketplace", version, headerStatus[0], headerStatus[1]])},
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
