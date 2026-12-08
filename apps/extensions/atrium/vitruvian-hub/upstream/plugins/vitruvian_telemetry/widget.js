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

const { html, hooks, state, editing, registerWidget, Icon, openSheet, Empty, t, locale } = window.DashHub;

const money = (n) => new Intl.NumberFormat(locale(), { style: "currency", currency: "USD", maximumFractionDigits: n >= 100 ? 0 : 2 }).format(n);
const kilo = (n) => n >= 1e9 ? `${+(n / 1e9).toFixed(1)}B` : n >= 1e6 ? `${+(n / 1e6).toFixed(1)}M` : n >= 1000 ? `${Math.round(n / 1000)}k` : `${n}`;

function when(resetsAt, now) {
  if (!resetsAt) return "";
  const minutes = Math.max(0, Math.round((resetsAt * 1000 - now) / 60000));
  if (minutes < 60) return t("vitruvian_telemetry.resets_in_n_min", { n: minutes });
  if (minutes < 48 * 60) return t("vitruvian_telemetry.resets_in_n_h", { n: Math.round(minutes / 60) });
  return t("vitruvian_telemetry.resets_in_n_d", { n: Math.round(minutes / 1440) });
}

function ago(ts, now) {
  if (!ts) return "";
  const minutes = Math.max(0, Math.round((now - ts * 1000) / 60000));
  if (minutes < 1) return t("vitruvian_telemetry.just_now");
  if (minutes < 60) return t("vitruvian_telemetry.n_min_ago", { n: minutes });
  if (minutes < 48 * 60) return t("vitruvian_telemetry.n_h_ago", { n: Math.round(minutes / 60) });
  return t("vitruvian_telemetry.n_d_ago", { n: Math.round(minutes / 1440) });
}

function activeWindows(provider, now) {
  return (provider.windows ?? []).filter((w) => !w.resets_at || w.resets_at * 1000 > now);
}

function TelemetryWidget({ w }) {
  const data = state.value.vitruvian_telemetry ?? {};
  const [now, setNow] = hooks.useState(Date.now());
  hooks.useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), 60000);
    return () => clearInterval(id);
  }, []);

  const mode = w.mode === "used" ? "used" : "remaining";
  const providers = (data.providers ?? []).filter((p) => !w.only || w.only === "all" || p.id === w.only);
  const rows = [];

  for (const p of providers) {
    const wins = activeWindows(p, now);
    for (const win of wins) {
      const pct = mode === "used" ? win.usedPercent : win.remainingPercent;
      rows.push({
        key: `${p.id}:${win.id}`,
        label: win.shortLabel || `${p.displayName} · ${win.label}`,
        pctText: mode === "used" ? t("vitruvian_telemetry.pct_used", { pct }) : t("vitruvian_telemetry.pct_left", { pct }),
        fillPct: pct,
        high: win.usedPercent >= 80,
        note: when(win.resets_at, now),
        used: win.usedPercent,
      });
    }
    if (!wins.length && p.spend) {
      rows.push({
        key: `${p.id}:spend`,
        label: p.displayName,
        pctText: money(p.spend.totalUsd ?? 0),
        fillPct: 100,
        high: false,
        note: t("vitruvian_telemetry.n_req", { n: p.spend.requests ?? 0 }),
        used: 0,
      });
    }
  }

  if (!rows.length) {
    return html`<${Empty} icon="activity" title=${t("vitruvian_telemetry.no_data_yet")} hint=${t("vitruvian_telemetry.no_data_hint")} />`;
  }

  const open = () => !editing.value && openSheet(TelemetrySheet, { mode });
  return html`
    <div class="vt" role="button" tabIndex="0" aria-label=${t("vitruvian_telemetry.open_details")} onClick=${open}
      onKeyDown=${(e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); open(); } }}>
      ${rows.map((r) => html`
        <div key=${r.key} class=${`vt-row${r.high ? " high" : ""}`}>
          <span class="vt-label">${r.label}</span>
          <span class="vt-pct">${r.pctText}</span>
          <span class="vt-track"><span class="vt-fill" style=${{ width: `${Math.min(100, Math.max(0, r.fillPct))}%` }} /></span>
          ${r.note && html`<span class="vt-note">${r.note}</span>`}
        </div>`)}
    </div>`;
}

function ProviderCard({ p, mode, now }) {
  const wins = activeWindows(p, now);
  return html`
    <section class="vts-card" aria-label=${p.displayName}>
      <header class="vts-head">
        <div class="vts-title-wrap">
          <span class="vts-name">${p.displayName}</span>
          ${p.account && html`<span class="vts-account">${p.account}</span>`}
        </div>
        ${p.plan && html`<span class="vts-plan">${p.plan}</span>`}
      </header>
      ${wins.length > 0 && html`
        <div class="vts-windows">
          ${wins.map((w) => {
            const pct = mode === "used" ? w.usedPercent : w.remainingPercent;
            return html`
              <div key=${w.id} class=${`vts-window${w.usedPercent >= 80 ? " high" : ""}`}>
                <span class="vts-label">${w.label}</span>
                <span class="vts-pct">${mode === "used" ? t("vitruvian_telemetry.pct_used", { pct }) : t("vitruvian_telemetry.pct_left", { pct })}</span>
                <span class="vts-track"><span class="vts-fill" style=${{ width: `${Math.min(100, Math.max(0, pct))}%` }} /></span>
                ${w.resets_at > 0 && html`<span class="vts-reset">${when(w.resets_at, now)}</span>`}
              </div>`;
          })}
        </div>`}
      ${p.spend && html`
        <div class="vts-spend">
          <div class="vts-spend-head">
            <span>${t("vitruvian_telemetry.last_n_days", { n: p.spend.periodDays ?? 7 })}</span>
            <b>${money(p.spend.totalUsd ?? 0)}</b>
          </div>
          ${(p.spend.routes ?? []).slice(0, 4).map((r) => html`
            <div key=${r.name} class="vts-route">
              <span>${r.name} · ${t("vitruvian_telemetry.n_req", { n: r.requests })}</span>
              <span>${money(r.costUsd)}</span>
            </div>`)}
          <div class="vts-meta">
            <span>${kilo(p.spend.tokens ?? 0)} ${t("vitruvian_telemetry.tokens")}</span>
            ${typeof p.spend.cacheHitPercent === "number" && html`<span>${Math.round(p.spend.cacheHitPercent)}% ${t("vitruvian_telemetry.cached")}</span>`}
            ${p.spend.sessions > 0 && html`<span>${t("vitruvian_telemetry.n_sess", { n: p.spend.sessions })}</span>`}
          </div>
        </div>`}
      ${!wins.length && !p.spend && p.statusNote && html`<p class="vts-quiet">${p.statusNote}</p>`}
      ${p.last_active_at > 0 && html`<p class="vts-quiet">${ago(p.last_active_at, now)}</p>`}
    </section>`;
}

function TelemetrySheet({ mode }) {
  const data = state.value.vitruvian_telemetry ?? {};
  const [busy, setBusy] = hooks.useState(false);
  const [now, setNow] = hooks.useState(Date.now());
  hooks.useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), 30000);
    return () => clearInterval(id);
  }, []);

  async function refresh() {
    setBusy(true);
    try {
      await fetch("/p/vitruvian_telemetry/refresh", { method: "POST" });
    } catch {}
    setBusy(false);
  }

  const providers = data.providers ?? [];
  const spending = data.spending;
  return html`
    <div class="sheet-body vts">
      <div class="vts-bar">
        <div>
          <h2 class="sheet-title">${t("vitruvian_telemetry.sheet_title")}</h2>
          ${data.updated_at > 0 && html`<p class="sheet-sub">${t("vitruvian_telemetry.updated_from", { when: ago(data.updated_at, now), source: data.source || "cli" })}</p>`}
        </div>
        <button class="vts-refresh" disabled=${busy} onClick=${refresh}>
          <${Icon} name="refresh-cw" size=${16} /><span>${busy ? t("vitruvian_telemetry.refreshing") : t("vitruvian_telemetry.refresh")}</span>
        </button>
      </div>
      ${providers.length ? html`
        <div class="vts-grid">
          ${providers.map((p) => html`<${ProviderCard} key=${p.id} p=${p} mode=${mode} now=${now} />`)}
        </div>`
        : html`<${Empty} icon="activity" title=${t("vitruvian_telemetry.no_data_yet")} hint=${t("vitruvian_telemetry.no_data_hint")} />`}
      ${spending && html`
        <section class="vts-total" aria-label=${t("vitruvian_telemetry.spending")}>
          <span class="vts-total-title">${t("vitruvian_telemetry.spending")}</span>
          <div class="vts-stats">
            <div><small>${t("vitruvian_telemetry.today")}</small><b>${money(spending.todayUsd ?? 0)}</b></div>
            <div><small>${t("vitruvian_telemetry.thirty_day_cost")}</small><b>${money(spending.thirtyDayUsd ?? 0)}</b></div>
            <div><small>${t("vitruvian_telemetry.thirty_day_tokens")}</small><b>${kilo(spending.thirtyDayTokens ?? 0)}</b></div>
            ${typeof spending.cacheHitPercent === "number" && html`<div><small>${t("vitruvian_telemetry.cached")}</small><b>${Math.round(spending.cacheHitPercent)}%</b></div>`}
          </div>
        </section>`}
    </div>`;
}

registerWidget("vitruvian_telemetry.usage", TelemetryWidget);
