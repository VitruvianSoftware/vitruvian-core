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
// live-context: the panel's /api/state payload as an OpenUI Lang v0.5 document.
// ---------------------------------------------------------------------------

/**
 * Converts live-context's /api/state payload into an OpenUI Lang v0.5 document:
 * a Card holding a Header, a Grid of four Kpis and a Table of recent Stop hook
 * verdicts.
 *
 * @param {Record<string, any> | null | undefined} state
 * @returns {string}
 */
export function toOpenUILang(state) {
  const s = state && typeof state === "object" ? state : {};
  const settings =
    s.settings && typeof s.settings === "object" ? s.settings : {};
  const snapshot =
    s.snapshot && typeof s.snapshot === "object" ? s.snapshot : {};
  const git =
    snapshot.git && typeof snapshot.git === "object" ? snapshot.git : {};
  const github =
    snapshot.github && typeof snapshot.github === "object"
      ? snapshot.github
      : {};
  const verdicts = asArray(s.verdicts).filter(
    (v) => v && typeof v === "object",
  );

  const mode = String(settings.mode || "log");
  const openPrs = asArray(github.openPrs);
  const mergedPrs = asArray(github.mergedPrs);
  const blocked = verdicts.filter((v) => v.verdict === "block").length;
  const passed = verdicts.filter((v) => v.verdict === "pass").length;

  const branch = String(git.branch || "—");
  const dirty = asNumber(git.dirtyCount);
  const headerTone =
    mode === "enforce" ? (blocked > 0 ? "warning" : "info") : "neutral";
  const headerStatus = s.snapshot || s.settings ? mode : "idle";

  const kpis = [
    call("Kpi", [
      "Git Branch",
      branch,
      dirty > 0 ? `${dirty} dirty file${dirty === 1 ? "" : "s"}` : "clean tree",
      dirty > 0 ? "warning" : "success",
    ]),
    call("Kpi", [
      "Open PRs",
      openPrs.length,
      `${mergedPrs.length} recently merged`,
      "info",
    ]),
    call("Kpi", [
      "Contract Mode",
      mode,
      settings.injectContract === false
        ? "injection off"
        : "injected each turn",
      mode === "enforce" ? "info" : "neutral",
    ]),
    call("Kpi", [
      "Stop Verdicts",
      verdicts.length,
      `${passed} pass · ${blocked} bounce`,
      blocked > 0 ? "warning" : "success",
    ]),
  ];

  const column = (title, cells) =>
    `Col(${openuiLiteral(title)}, ${list(cells.map(openuiLiteral), "    ")})`;
  const columns = [
    column(
      "Conversation",
      verdicts.map((v) => String(v.conversationId ?? v.session ?? "?")),
    ),
    column(
      "Mode",
      verdicts.map((v) => String(v.mode ?? "log")),
    ),
    column(
      "Chars",
      verdicts.map((v) => String(asNumber(v.chars))),
    ),
    column(
      "Verdict",
      verdicts.map((v) =>
        v.verdict === "block" ? "✗ fail (filler)" : "✓ pass",
      ),
    ),
  ];

  const version = s.version ? `v${s.version}` : "";
  return `# live-context state as OpenUI Lang v0.5
root = Card([
  ${call("Header", ["Live Context", version, headerStatus, headerTone])},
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
