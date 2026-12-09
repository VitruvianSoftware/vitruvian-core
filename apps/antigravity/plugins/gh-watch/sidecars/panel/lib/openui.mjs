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
// gh-watch: the panel's /api/state payload as an OpenUI Lang v0.5 document.
// ---------------------------------------------------------------------------

// How many checks are failing on a watched pull request.
function failingCount(watch) {
  if (Array.isArray(watch.failing)) return watch.failing.length;
  if (Array.isArray(watch.failingChecks)) return watch.failingChecks.length;
  return asNumber(watch.counts?.fail);
}

// One word or two on where a watched pull request stands. The leading mark
// (✓ ✗ •) is what renderNodeToHtml's Table colours a cell by.
function watchStatus(watch) {
  if (watch.closed) {
    const state = String(watch.prState ?? "").toUpperCase();
    return state === "MERGED" ? "✓ merged" : "closed";
  }
  if (watch.lastError) return "✗ unreadable";
  const failing = failingCount(watch);
  if (failing > 0) return `✗ ${failing} failing`;
  if (watch.conflicting) return "✗ conflict";
  if (watch.queued) {
    const at = asNumber(watch.queuePosition);
    return at > 0 ? `• queued #${at}` : "• queued";
  }
  if (asNumber(watch.counts?.pending) > 0) return "• running";
  if (watch.isDraft) return "draft";
  if (!watch.counts) return "• not read yet";
  return "✓ green";
}

function watchChecks(watch) {
  const c = watch.counts;
  if (!c) return "";
  return `${asNumber(c.pass)} ok · ${asNumber(c.fail)} red · ${asNumber(c.pending)} running`;
}

/**
 * Converts gh-watch's /api/state payload into an OpenUI Lang v0.5 document:
 * a Card holding a Header, a Grid of four Kpis and a Table with one row per
 * watched pull request. Every field is optional; an empty or missing state
 * gives a valid document with zeros and an empty table.
 *
 * @param {Record<string, any> | null | undefined} state
 * @returns {string}
 */
export function toOpenUILang(state) {
  const s = state && typeof state === "object" ? state : {};
  const watches = asArray(s.watches)
    .filter((w) => w && typeof w === "object")
    // Same order as the panel: open first, then newest first.
    .sort((a, b) =>
      Boolean(a.closed) === Boolean(b.closed)
        ? asNumber(b.addedAt) - asNumber(a.addedAt)
        : a.closed
          ? 1
          : -1,
    );
  const open = watches.filter((w) => !w.closed);
  const failing = open.filter((w) => failingCount(w) > 0).length;
  const running = open.filter((w) => asNumber(w.counts?.pending) > 0).length;
  const queued = open.filter((w) => w.queued).length;
  const flaky = asArray(s.flaky).filter((f) => f && typeof f === "object");
  const pace = s.pace && typeof s.pace === "object" ? s.pace : {};
  const reviews = asArray(s.lists?.reviews?.items).length;

  const header = failing
    ? [`${failing} failing`, "danger"]
    : running
      ? [`${running} running`, "info"]
      : open.length
        ? ["all green", "success"]
        : ["idle", "neutral"];

  const flakyTop = flaky[0]
    ? `top: ${flaky[0].name ?? "?"} ×${asNumber(flaky[0].count)}`
    : "none recorded";
  const interval = Number(pace.intervalSeconds);
  const paceValue =
    Number.isFinite(interval) && interval > 0 ? `${interval}s` : "—";
  const paceNote = [pace.mode, pace.reason].filter(Boolean).join(" · ");

  const kpis = [
    call("Kpi", [
      "Watched PRs",
      watches.length,
      `${open.length} open · ${queued} queued · ${reviews} to review`,
      "info",
    ]),
    call("Kpi", [
      "Failing",
      failing,
      failing ? "PRs with red checks" : "nothing red",
      failing ? "danger" : "success",
    ]),
    call("Kpi", [
      "Flaky checks",
      flaky.length,
      flakyTop,
      flaky.length ? "warning" : "neutral",
    ]),
    call("Kpi", [
      "Pace",
      paceValue,
      paceNote,
      pace.mode === "fast" ? "info" : "neutral",
    ]),
  ];

  const column = (title, cells) =>
    `Col(${openuiLiteral(title)}, ${list(cells.map(openuiLiteral), "    ")})`;
  const label = (w) =>
    w.repo && w.number !== undefined
      ? `${w.repo}#${w.number}`
      : String(w.key ?? "?");
  const columns = [
    column("PR", watches.map(label)),
    column(
      "Title",
      watches.map((w) => w.title ?? ""),
    ),
    column("Status", watches.map(watchStatus)),
    column("Checks", watches.map(watchChecks)),
  ];

  const version = s.version ? `v${s.version}` : "";
  return `# gh-watch state as OpenUI Lang v0.5
root = Card([
  ${call("Header", ["GH Watch", version, header[0], header[1]])},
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
