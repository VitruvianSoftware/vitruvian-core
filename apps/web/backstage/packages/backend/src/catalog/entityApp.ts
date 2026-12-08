// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

export const ENTITY_APP_URI = "ui://backstage/entity" as const;
export const MCP_APP_MIME_TYPE = "text/html;profile=mcp-app" as const;

export const ENTITY_APP_HTML = `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Backstage Entity &amp; Scorecard</title>
<style>
  :root {
    --bg: #f6f7f9;
    --surface: #ffffff;
    --surface-alt: #f0f2f5;
    --border: #d7dce3;
    --ink: #111827;
    --ink-muted: #556070;
    --accent: #3b6ea5;
    --ok: #1f7a4c;
    --ok-bg: #e7f6ee;
    --warn: #9a6700;
    --warn-bg: #fdf3dc;
    --crit: #b42318;
    --crit-bg: #fdecec;
    --mono: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
    --sans: system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif;
  }
  @media (prefers-color-scheme: dark) {
    :root:not([data-theme="light"]) {
      --bg: #0c1016;
      --surface: #141a23;
      --surface-alt: #1b2330;
      --border: #2a3444;
      --ink: #eef2f6;
      --ink-muted: #9aa7b8;
      --accent: #6ea3d8;
      --ok: #46c182;
      --ok-bg: rgba(70, 193, 130, 0.14);
      --warn: #e3a73b;
      --warn-bg: rgba(227, 167, 59, 0.14);
      --crit: #f06a60;
      --crit-bg: rgba(240, 106, 96, 0.14);
    }
  }
  :root[data-theme="dark"] {
    --bg: #0c1016;
    --surface: #141a23;
    --surface-alt: #1b2330;
    --border: #2a3444;
    --ink: #eef2f6;
    --ink-muted: #9aa7b8;
    --accent: #6ea3d8;
    --ok: #46c182;
    --ok-bg: rgba(70, 193, 130, 0.14);
    --warn: #e3a73b;
    --warn-bg: rgba(227, 167, 59, 0.14);
    --crit: #f06a60;
    --crit-bg: rgba(240, 106, 96, 0.14);
  }
  * { box-sizing: border-box; }
  body {
    margin: 0;
    padding: 13px;
    background: var(--bg);
    color: var(--ink);
    font: 13px/1.45 var(--sans);
  }
  .plate {
    max-width: 760px;
    margin: 0 auto;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 16px;
    display: flex;
    flex-direction: column;
    gap: 13px;
  }
  .header {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    gap: 12px;
    border-bottom: 1px solid var(--border);
    padding-bottom: 12px;
  }
  .kicker {
    font: 600 10px/1.2 var(--mono);
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--ink-muted);
    margin-bottom: 4px;
  }
  h1 {
    margin: 0;
    font-size: 17px;
    line-height: 1.25;
    font-weight: 650;
  }
  .meta-ref {
    font: 11px/1.4 var(--mono);
    color: var(--ink-muted);
    margin-top: 3px;
    word-break: break-all;
  }
  .header-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
  }
  .pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 3px 8px;
    border-radius: 4px;
    border: 1px solid var(--border);
    background: var(--surface-alt);
    font: 600 10px/1.2 var(--mono);
    text-transform: uppercase;
    letter-spacing: 0.05em;
  }
  .pill[data-tone="ok"] { color: var(--ok); background: var(--ok-bg); border-color: var(--ok); }
  .pill[data-tone="warn"] { color: var(--warn); background: var(--warn-bg); border-color: var(--warn); }
  .pill[data-tone="crit"] { color: var(--crit); background: var(--crit-bg); border-color: var(--crit); }
  .dot {
    width: 7px;
    height: 7px;
    background: currentColor;
    display: inline-block;
  }
  button {
    appearance: none;
    border: 1px solid var(--border);
    background: var(--surface-alt);
    color: var(--ink);
    border-radius: 4px;
    padding: 5px 10px;
    font: 600 12px/1.2 var(--sans);
    cursor: pointer;
  }
  button:hover:not(:disabled) {
    border-color: var(--accent);
  }
  button:disabled {
    opacity: 0.55;
    cursor: not-allowed;
  }
  .tags {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .tag {
    font: 600 10px/1.2 var(--mono);
    text-transform: uppercase;
    letter-spacing: 0.05em;
    padding: 2px 7px;
    border-radius: 3px;
    border: 1px solid var(--border);
    background: var(--surface-alt);
    color: var(--ink-muted);
  }
  .tag[data-tone="accent"] { color: var(--accent); border-color: var(--accent); }
  .tag[data-tone="ok"] { color: var(--ok); background: var(--ok-bg); border-color: var(--ok); }
  .tag[data-tone="warn"] { color: var(--warn); background: var(--warn-bg); border-color: var(--warn); }
  .tag[data-tone="sanguine"] { color: var(--crit); background: var(--crit-bg); border-color: var(--crit); }
  .banner {
    border: 1px solid var(--border);
    border-left: 3px solid var(--accent);
    background: var(--surface-alt);
    border-radius: 4px;
    padding: 8px 10px;
  }
  .banner[data-tone="warn"] { border-left-color: var(--warn); background: var(--warn-bg); }
  .banner[data-tone="err"] { border-left-color: var(--crit); background: var(--crit-bg); }
  .banner[data-tone="ok"] { border-left-color: var(--ok); background: var(--ok-bg); }
  .banner[hidden] { display: none; }
  .banner-label {
    font: 700 10px/1.2 var(--mono);
    text-transform: uppercase;
    letter-spacing: 0.06em;
    margin-bottom: 2px;
  }
  .metrics {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(140px, 1fr));
    gap: 8px;
  }
  .metric {
    border: 1px solid var(--border);
    background: var(--surface-alt);
    border-radius: 4px;
    padding: 8px 10px;
  }
  .metric-label {
    font: 600 10px/1.2 var(--mono);
    text-transform: uppercase;
    color: var(--ink-muted);
    letter-spacing: 0.05em;
  }
  .metric-value {
    font: 700 18px/1.3 var(--mono);
    margin-top: 2px;
  }
  .metric-delta {
    font: 11px/1.3 var(--mono);
    color: var(--ink-muted);
  }
  .meter-wrap {
    display: flex;
    flex-direction: column;
    gap: 5px;
  }
  .meter-head {
    display: flex;
    justify-content: space-between;
    font: 600 11px/1.2 var(--mono);
    color: var(--ink-muted);
  }
  .meter-track {
    height: 8px;
    width: 100%;
    background: var(--surface-alt);
    border: 1px solid var(--border);
    border-radius: 2px;
    overflow: hidden;
  }
  .meter-fill {
    height: 100%;
    width: 0%;
    background: var(--accent);
    transition: width 160ms ease;
  }
  .meter-fill[data-tone="warn"] { background: var(--warn); }
  .meter-fill[data-tone="crit"] { background: var(--crit); }
  .meter-fill[data-tone="ok"] { background: var(--ok); }
  .ledger {
    border: 1px solid var(--border);
    border-radius: 4px;
    overflow: hidden;
  }
  .ledger-row {
    display: grid;
    grid-template-columns: 150px 1fr;
    gap: 10px;
    padding: 6px 10px;
    border-top: 1px solid var(--border);
  }
  .ledger-row:first-child { border-top: none; }
  .ledger-key {
    font: 600 11px/1.4 var(--mono);
    color: var(--ink-muted);
  }
  .ledger-val {
    font: 12px/1.4 var(--mono);
    word-break: break-word;
  }
  .tracks {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(160px, 1fr));
    gap: 8px;
  }
  .tracks[hidden] { display: none; }
  .track-card {
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 8px 10px;
    background: var(--surface-alt);
  }
  .track-title {
    font: 600 11px/1.3 var(--sans);
  }
  .track-meta {
    font: 11px/1.3 var(--mono);
    color: var(--ink-muted);
    margin-top: 2px;
  }
</style>
</head>
<body>
  <main class="plate">
    <header class="header">
      <div>
        <div class="kicker" id="entity-kicker">BACKSTAGE · ENTITY</div>
        <h1 id="entity-title">Waiting for entity payload…</h1>
        <div class="meta-ref" id="entity-ref">ui://backstage/entity</div>
      </div>
      <div class="header-actions">
        <span class="pill" id="bridge-pill" data-tone="warn"><span class="dot"></span><span id="bridge-status">connecting</span></span>
        <button id="btn-refresh" type="button" disabled>Refresh</button>
      </div>
    </header>

    <div class="tags" id="tags-row"></div>

    <section class="banner" id="status-banner" hidden>
      <div class="banner-label" id="status-banner-label">Status</div>
      <div id="status-banner-body"></div>
    </section>

    <section class="banner" id="summary-banner" hidden>
      <div class="banner-label" id="summary-label">Summary</div>
      <div id="summary-body"></div>
    </section>

    <section class="metrics" id="metrics-row"></section>

    <section class="meter-wrap">
      <div class="meter-head">
        <span id="meter-label">Scorecard maturity</span>
        <span id="meter-value">0%</span>
      </div>
      <div class="meter-track">
        <div class="meter-fill" id="meter-fill" data-tone="default"></div>
      </div>
    </section>

    <section class="tracks" id="tracks-row" hidden></section>

    <section class="ledger" id="ledger-rows"></section>
  </main>

<script>
(function () {
  "use strict";

  var PROTOCOL_VERSION = "2026-01-26";
  var APP_INFO = { name: "vitruvian-backstage-mcp", version: "0.1.0" };
  var pending = new Map();
  var nextId = 1;
  var connected = false;
  var busy = false;
  var currentEntityRef = "";

  function $(id) {
    return document.getElementById(id);
  }

  function clearChildren(el) {
    while (el.firstChild) {
      el.removeChild(el.firstChild);
    }
  }

  function applyTheme(theme) {
    if (theme === "dark" || theme === "light") {
      document.documentElement.dataset.theme = theme;
    }
  }

  function setBridgeState(tone, text) {
    var pill = $("bridge-pill");
    pill.dataset.tone = tone;
    $("bridge-status").textContent = text;
  }

  function showStatusBanner(tone, label, body) {
    var el = $("status-banner");
    el.hidden = false;
    el.dataset.tone = tone || "info";
    $("status-banner-label").textContent = label || "Status";
    $("status-banner-body").textContent = body || "";
  }

  function hideStatusBanner() {
    $("status-banner").hidden = true;
  }

  function setRefreshEnabled(enabled) {
    $("btn-refresh").disabled = !enabled || busy || !currentEntityRef;
  }

  function renderTags(tags) {
    var row = $("tags-row");
    clearChildren(row);
    for (var i = 0; i < tags.length; i++) {
      var item = tags[i];
      var span = document.createElement("span");
      span.className = "tag";
      if (item.tone) {
        span.dataset.tone = item.tone;
      }
      span.textContent = item.text;
      row.appendChild(span);
    }
  }

  function renderMetrics(metrics) {
    var row = $("metrics-row");
    clearChildren(row);
    for (var i = 0; i < metrics.length; i++) {
      var m = metrics[i];
      var card = document.createElement("div");
      card.className = "metric";
      var label = document.createElement("div");
      label.className = "metric-label";
      label.textContent = m.label || "";
      var val = document.createElement("div");
      val.className = "metric-value";
      val.textContent = m.value != null ? String(m.value) : "-";
      card.appendChild(label);
      card.appendChild(val);
      if (m.delta) {
        var delta = document.createElement("div");
        delta.className = "metric-delta";
        delta.textContent = m.delta;
        card.appendChild(delta);
      }
      row.appendChild(card);
    }
  }

  function renderLedger(items) {
    var container = $("ledger-rows");
    clearChildren(container);
    for (var i = 0; i < items.length; i++) {
      var item = items[i];
      var row = document.createElement("div");
      row.className = "ledger-row";
      var keyEl = document.createElement("div");
      keyEl.className = "ledger-key";
      keyEl.textContent = item.key || "";
      var valEl = document.createElement("div");
      valEl.className = "ledger-val";
      valEl.textContent = item.value != null ? String(item.value) : "-";
      row.appendChild(keyEl);
      row.appendChild(valEl);
      container.appendChild(row);
    }
  }

  function renderTracks(tracks) {
    var container = $("tracks-row");
    clearChildren(container);
    if (!Array.isArray(tracks) || tracks.length === 0) {
      container.hidden = true;
      return;
    }
    container.hidden = false;
    for (var i = 0; i < tracks.length; i++) {
      var t = tracks[i];
      var card = document.createElement("div");
      card.className = "track-card";
      var title = document.createElement("div");
      title.className = "track-title";
      title.textContent = t.title || t.name || t.id || "Track";
      var meta = document.createElement("div");
      meta.className = "track-meta";
      var pct = t.scorePercent != null ? t.scorePercent + "%" : "";
      var level = t.level || t.tier || "";
      meta.textContent = [level, pct].filter(Boolean).join(" · ");
      card.appendChild(title);
      card.appendChild(meta);
      container.appendChild(card);
    }
  }

  function renderPayload(payload) {
    if (!payload || typeof payload !== "object") return;

    var surface = payload.surface && typeof payload.surface === "object"
      ? payload.surface
      : (payload.catalogId && Array.isArray(payload.components) ? payload : null);

    var dm = surface && surface.dataModel && typeof surface.dataModel === "object"
      ? surface.dataModel
      : null;

    var entity = (dm && dm.entity) || payload.entity || null;
    var scorecard = (dm && dm.scorecard) || payload.scorecard || null;
    var components = surface && Array.isArray(surface.components) ? surface.components : [];

    var rootCard = null;
    var bannerComp = null;
    var meterComp = null;
    var ledgerComp = null;
    var tagComps = [];
    var metricComps = [];

    for (var i = 0; i < components.length; i++) {
      var c = components[i];
      if (!c || typeof c !== "object") continue;
      if (c.component === "VCard" && !rootCard) rootCard = c;
      else if (c.component === "VBanner" && !bannerComp) bannerComp = c;
      else if (c.component === "VMeter" && !meterComp) meterComp = c;
      else if (c.component === "VKeyValue" && !ledgerComp) ledgerComp = c;
      else if (c.component === "VTag") tagComps.push({ text: String(c.text || ""), tone: c.tone || "neutral" });
      else if (c.component === "VMetric") metricComps.push({ label: String(c.label || ""), value: String(c.value || ""), delta: c.delta ? String(c.delta) : "" });
    }

    var ref = payload.entity_ref ||
      (entity && (entity.entityRef || entity.entity_ref)) ||
      (rootCard && rootCard.meta) ||
      "";
    if (ref) {
      currentEntityRef = String(ref);
    }

    $("entity-kicker").textContent = (rootCard && rootCard.kicker) ||
      ("BACKSTAGE · " + String((entity && entity.kind) || "ENTITY").toUpperCase());
    $("entity-title").textContent = (rootCard && rootCard.title) ||
      (entity && (entity.title || entity.name)) ||
      currentEntityRef ||
      "Backstage Entity";
    $("entity-ref").textContent = currentEntityRef || "ui://backstage/entity";

    if (tagComps.length > 0) {
      renderTags(tagComps);
    } else if (entity) {
      var fallbackTags = [];
      if (entity.kind) fallbackTags.push({ text: String(entity.kind).toUpperCase(), tone: "accent" });
      if (entity.lifecycle) fallbackTags.push({ text: String(entity.lifecycle).toUpperCase(), tone: "ok" });
      if (scorecard && scorecard.overallTier) fallbackTags.push({ text: String(scorecard.overallTier).toUpperCase() + " TIER", tone: "ok" });
      renderTags(fallbackTags);
    }

    if (bannerComp) {
      $("summary-banner").hidden = false;
      $("summary-banner").dataset.tone = bannerComp.tone || "info";
      $("summary-label").textContent = bannerComp.label || "Summary";
      $("summary-body").textContent = bannerComp.body || "";
    } else if (entity && entity.description) {
      $("summary-banner").hidden = false;
      $("summary-banner").dataset.tone = "info";
      $("summary-label").textContent = "Summary";
      $("summary-body").textContent = entity.description;
    } else {
      $("summary-banner").hidden = true;
    }

    if (metricComps.length > 0) {
      renderMetrics(metricComps);
    } else if (scorecard) {
      renderMetrics([
        { label: "Maturity Score", value: String(scorecard.overallScore ?? 0) + "%", delta: scorecard.overallTier || "" },
        { label: "Checks Passed", value: String(scorecard.passedChecks ?? 0) + "/" + String(scorecard.totalChecks ?? 0), delta: scorecard.archetype || "" },
      ]);
    }

    var meterRatio = 0;
    var meterTone = "default";
    var meterText = "Scorecard maturity";
    if (meterComp && typeof meterComp.value === "number") {
      meterRatio = Math.max(0, Math.min(1, meterComp.value));
      meterTone = meterComp.tone || "default";
      meterText = meterComp.label || meterText;
    } else if (scorecard && typeof scorecard.overallScore === "number") {
      meterRatio = Math.max(0, Math.min(1, scorecard.overallScore / 100));
      meterTone = meterRatio >= 0.8 ? "ok" : meterRatio >= 0.5 ? "warn" : "crit";
      meterText = "Operational maturity · " + Math.round(meterRatio * 100) + "%";
    }
    var pct = Math.round(meterRatio * 100);
    $("meter-label").textContent = meterText;
    $("meter-value").textContent = pct + "%";
    var fill = $("meter-fill");
    fill.style.width = pct + "%";
    fill.dataset.tone = meterTone === "default" && pct >= 80 ? "ok" : meterTone;

    renderTracks(scorecard && scorecard.tracks);

    if (ledgerComp && Array.isArray(ledgerComp.items)) {
      renderLedger(ledgerComp.items);
    } else if (entity) {
      var rows = [];
      if (currentEntityRef) rows.push({ key: "Entity Ref", value: currentEntityRef });
      if (entity.owner) rows.push({ key: "Owner", value: entity.owner });
      if (entity.lifecycle) rows.push({ key: "Lifecycle", value: entity.lifecycle });
      if (entity.system) rows.push({ key: "System", value: entity.system });
      renderLedger(rows);
    }

    setRefreshEnabled(connected);
  }

  function parseToolPayload(result) {
    if (!result || typeof result !== "object") return null;
    if (result.structuredContent && typeof result.structuredContent === "object") {
      return result.structuredContent;
    }
    var first = Array.isArray(result.content) ? result.content[0] : null;
    if (first && typeof first.text === "string") {
      try {
        return JSON.parse(first.text);
      } catch (_err) {
        return { message: first.text };
      }
    }
    return null;
  }

  function handleToolResult(result) {
    if (!result || typeof result !== "object") return;
    var payload = parseToolPayload(result);
    if (result.isError) {
      var msg = (payload && payload.message) ||
        (Array.isArray(result.content) && result.content[0] && result.content[0].text) ||
        "Tool execution failed.";
      showStatusBanner("err", "Error", msg);
      return;
    }
    if (!payload) return;
    hideStatusBanner();
    renderPayload(payload);
  }

  function postRPC(msg) {
    window.parent.postMessage(Object.assign({ jsonrpc: "2.0" }, msg), "*");
  }

  function requestRPC(method, params) {
    return new Promise(function (resolve, reject) {
      var id = nextId++;
      pending.set(id, { resolve: resolve, reject: reject });
      postRPC({ id: id, method: method, params: params });
    });
  }

  window.addEventListener("message", function (event) {
    if (event.source !== window.parent) return;
    var msg = event.data;
    if (!msg || msg.jsonrpc !== "2.0") return;

    if (msg.id != null && pending.has(msg.id)) {
      var waiter = pending.get(msg.id);
      pending.delete(msg.id);
      if (msg.error) {
        waiter.reject(new Error(msg.error.message || "Host RPC error"));
      } else {
        waiter.resolve(msg.result);
      }
      return;
    }

    if (msg.method === "ui/notifications/tool-result") {
      handleToolResult(msg.params);
    } else if (msg.method === "ui/notifications/host-context-changed") {
      var p = msg.params || {};
      applyTheme(p.theme || (p.hostContext && p.hostContext.theme));
    }
  });

  $("btn-refresh").addEventListener("click", function () {
    if (!connected || busy || !currentEntityRef) return;
    busy = true;
    setRefreshEnabled(false);
    showStatusBanner("warn", "Refreshing", "Fetching latest catalog metadata and scorecard…");
    requestRPC("tools/call", {
      name: "render_entity_a2ui_surface",
      arguments: {
        entity_ref: currentEntityRef,
        include_scorecard: true
      }
    }).then(function (res) {
      handleToolResult(res);
      if (!res || !res.isError) {
        showStatusBanner("ok", "Updated", "Entity surface and scorecard refreshed.");
      }
    }).catch(function (err) {
      showStatusBanner("err", "Refresh failed", err && err.message ? err.message : "Unable to refresh entity.");
    }).finally(function () {
      busy = false;
      setRefreshEnabled(connected);
    });
  });

  function init() {
    if (window.parent === window) {
      setBridgeState("warn", "standalone");
      setRefreshEnabled(false);
      showStatusBanner(
        "warn",
        "Standalone Preview",
        "Opened outside an MCP host. Invoke render_entity_a2ui_surface from an MCP Apps-capable client for ui://backstage/entity."
      );
      return;
    }

    requestRPC("ui/initialize", {
      protocolVersion: PROTOCOL_VERSION,
      appInfo: APP_INFO,
      appCapabilities: {}
    }).then(function (initResult) {
      if (initResult && initResult.hostContext && initResult.hostContext.theme) {
        applyTheme(initResult.hostContext.theme);
      }
      postRPC({ method: "ui/notifications/initialized", params: {} });
      connected = true;
      setBridgeState("ok", "ready");
      setRefreshEnabled(true);
    }).catch(function (err) {
      setBridgeState("crit", "disconnected");
      setRefreshEnabled(false);
      showStatusBanner(
        "err",
        "Bridge Error",
        err && err.message ? err.message : "Failed to initialize MCP App host bridge."
      );
    });
  }

  init();
})();
</script>
</body>
</html>
`;

export function renderEntityAppHtml(): string {
  return ENTITY_APP_HTML;
}

export function createEntityMcpAppResource() {
  return {
    uri: ENTITY_APP_URI,
    name: "backstage-entity",
    title: "Backstage Entity & Scorecard",
    description:
      "Interactive MCP App view for Backstage catalog entity metadata and Level 3 operational maturity scorecards.",
    mimeType: MCP_APP_MIME_TYPE,
    text: ENTITY_APP_HTML,
  };
}

export function sendEntityMcpAppHtml(
  _req: unknown,
  res: {
    setHeader(name: string, value: string): void;
    status(code: number): { send(body: string): unknown };
  },
): void {
  res.setHeader("Content-Type", MCP_APP_MIME_TYPE);
  res.setHeader("X-Content-Type-Options", "nosniff");
  res.status(200).send(ENTITY_APP_HTML);
}
