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

import { fmtSize, summariseWorktrees, totalCacheKb } from "./core.mjs";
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
// worktree-band: the panel's /api/state payload as an OpenUI Lang v0.5 document.
// ---------------------------------------------------------------------------

function prStatusText(w) {
  const pr = w.pr;
  if (!pr || typeof pr !== "object") return "no PR";
  const num = pr.number !== undefined ? `#${pr.number}` : "PR";
  const state = String(pr.state ?? "").toUpperCase();
  if (state === "MERGED") return `✓ ${num} merged`;
  if (state === "CLOSED") return `${num} closed`;
  const c = pr.checks;
  if (!c || !c.total) return `${num}${pr.isDraft ? " draft" : ""}`;
  if (c.failed > 0) return `✗ ${num} (${c.failed} failed)`;
  if (c.running > 0) return `• ${num} (${c.passed}/${c.total})`;
  return `✓ ${num} (${c.passed}/${c.total})`;
}

function diskText(w) {
  const tree = fmtSize(w.treeKb);
  const bazelKb = totalCacheKb(w.caches);
  const bazel =
    Array.isArray(w.caches) && w.caches.length > 0 ? fmtSize(bazelKb) : "none";
  return `tree ${tree} · bazel ${bazel}`;
}

function cleanupStatusText(w) {
  switch (w.cleanup) {
    case "ready":
      return "✓ ready to clean";
    case "blocked":
      return `✗ blocked${w.note ? `: ${w.note}` : ""}`;
    case "running":
      return "• cleaning up…";
    case "done":
      return `✓ cleaned${w.note ? `: ${w.note}` : ""}`;
    case "failed":
      return `✗ failed${w.note ? `: ${w.note}` : ""}`;
    default:
      return w.note ? `• ${w.note}` : "active";
  }
}

/**
 * Converts worktree-band's /api/state payload into an OpenUI Lang v0.5
 * document: a Card holding a Header, a Grid of four Kpis and a Table with one
 * row per tracked worktree.
 *
 * @param {Record<string, any> | null | undefined} state
 * @returns {string}
 */
export function toOpenUILang(state) {
  const s = state && typeof state === "object" ? state : {};
  const summary = summariseWorktrees(s.worktrees);
  const items = summary.items;

  const header = summary.readyCount
    ? [`${summary.readyCount} ready to clean`, "success"]
    : summary.failingPrs
      ? [`${summary.failingPrs} failing`, "danger"]
      : summary.total
        ? [`${summary.total} tracked`, "info"]
        : ["idle", "neutral"];

  const kpis = [
    call("Kpi", [
      "Worktrees",
      summary.total,
      `${summary.linked} linked · ${summary.mergedPrs} merged`,
      "info",
    ]),
    call("Kpi", [
      "Ready to Clean",
      summary.readyCount,
      summary.readyCount
        ? `${fmtSize(summary.reclaimableKb)} reclaimable`
        : "none ready",
      summary.readyCount ? "success" : "neutral",
    ]),
    call("Kpi", [
      "Worktree Disk",
      fmtSize(summary.totalTreeKb),
      "active checkouts",
      "info",
    ]),
    call("Kpi", [
      "Bazel Disk",
      fmtSize(summary.totalBazelKb),
      "isolated output bases",
      summary.totalBazelKb > 0 ? "warning" : "neutral",
    ]),
  ];

  const column = (title, cells) =>
    `Col(${openuiLiteral(title)}, ${list(cells.map(openuiLiteral), "    ")})`;

  const columns = [
    column(
      "Branch",
      items.map((w) => String(w.branch ?? w.root ?? "?")),
    ),
    column("PR", items.map(prStatusText)),
    column("Disk", items.map(diskText)),
    column("Cleanup", items.map(cleanupStatusText)),
  ];

  const version = s.version ? `v${s.version}` : "";
  return `# worktree-band state as OpenUI Lang v0.5
root = Card([
  ${call("Header", ["Worktree Band", version, header[0], header[1]])},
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
