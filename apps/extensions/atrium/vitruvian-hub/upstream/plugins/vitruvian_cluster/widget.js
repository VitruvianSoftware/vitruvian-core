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

const { html, hooks, state, editing, registerWidget, Icon, openSheet, Empty, t } = window.DashHub;

const ID = "vitruvian_cluster";

function ago(ts, now) {
  if (!ts) return "";
  const minutes = Math.max(0, Math.round((now - ts * 1000) / 60000));
  if (minutes < 1) return t("vitruvian_cluster.just_now");
  if (minutes < 60) return t("vitruvian_cluster.n_min_ago", { n: minutes });
  return t("vitruvian_cluster.n_h_ago", { n: Math.round(minutes / 60) });
}

function useNow(ms) {
  const [now, setNow] = hooks.useState(Date.now());
  hooks.useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), ms);
    return () => clearInterval(id);
  }, []);
  return now;
}

function rows(data) {
  const nodes = data.nodes ?? {};
  const pods = data.pods ?? {};
  const apps = data.apps ?? {};
  const alerts = data.alerts ?? {};
  const out = [
    { key: "nodes", label: t("vitruvian_cluster.nodes"), text: `${nodes.ready ?? 0}/${nodes.total ?? 0}`, bad: (nodes.ready ?? 0) < (nodes.total ?? 0) },
    { key: "apps", label: t("vitruvian_cluster.apps"), text: `${apps.healthy ?? 0}/${apps.total ?? 0}`, bad: (apps.healthy ?? 0) < (apps.total ?? 0) },
    { key: "pods", label: t("vitruvian_cluster.failing_pods"), text: `${pods.unhealthy ?? 0}`, bad: (pods.unhealthy ?? 0) > 0 },
  ];
  if (alerts.configured) {
    out.push({ key: "alerts", label: t("vitruvian_cluster.alerts"), text: alerts.error ? t("vitruvian_cluster.unavailable") : `${alerts.firing ?? 0}`, bad: alerts.error || (alerts.firing ?? 0) > 0 });
  }
  return out;
}

function ClusterWidget() {
  const data = state.value[ID];
  if (!data) {
    return html`<${Empty} icon="server" title=${t("vitruvian_cluster.no_data_yet")} hint=${t("vitruvian_cluster.no_data_hint")} />`;
  }
  const open = () => !editing.value && openSheet(ClusterSheet, {});
  const status = data.status || "offline";
  return html`
    <div class=${`vc vc-${status}`} role="button" tabIndex="0" aria-label=${t("vitruvian_cluster.open_details")} onClick=${open}
      onKeyDown=${(e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); open(); } }}>
      <div class="vc-head">
        <span class="vc-dot" aria-hidden="true" />
        <span class="vc-status">${t(`vitruvian_cluster.status_${status}`)}</span>
      </div>
      ${data.reachable
        ? html`<div class="vc-grid">${rows(data).map((r) => html`
            <div key=${r.key} class=${`vc-row${r.bad ? " bad" : ""}`}>
              <span class="vc-label">${r.label}</span>
              <span class="vc-val">${r.text}</span>
            </div>`)}</div>`
        : html`<p class="vc-note">${t(`vitruvian_cluster.error_${data.error || "unreachable"}`)}</p>`}
    </div>`;
}

function Section({ title, children }) {
  return html`<section class="vcs-card"><h3 class="vcs-title">${title}</h3>${children}</section>`;
}

function ClusterSheet() {
  const data = state.value[ID] ?? {};
  const now = useNow(30000);
  const [busy, setBusy] = hooks.useState(false);
  async function refresh() {
    setBusy(true);
    try {
      await fetch(`/p/${ID}/refresh`, { method: "POST" });
    } catch {}
    setBusy(false);
  }
  const nodes = data.nodes?.items ?? [];
  const apps = data.apps?.items ?? [];
  const pods = data.pods?.items ?? [];
  const alerts = data.alerts?.items ?? [];
  return html`
    <div class="sheet-body vcs">
      <div class="vcs-bar">
        <div>
          <h2 class="sheet-title">${t("vitruvian_cluster.sheet_title")}</h2>
          ${data.updated_at > 0 && html`<p class="sheet-sub">${t("vitruvian_cluster.updated", { when: ago(data.updated_at, now) })}${data.context ? ` · ${data.context}` : ""}</p>`}
        </div>
        <button class="vcs-refresh" disabled=${busy} onClick=${refresh}>
          <${Icon} name="refresh-cw" size=${16} /><span>${busy ? t("vitruvian_cluster.refreshing") : t("vitruvian_cluster.refresh")}</span>
        </button>
      </div>
      ${!data.reachable && html`<p class="vc-note">${t(`vitruvian_cluster.error_${data.error || "unreachable"}`)}</p>`}
      ${nodes.length > 0 && html`<${Section} title=${t("vitruvian_cluster.nodes")}>
        ${nodes.map((n) => html`<div key=${n.name} class=${`vcs-item${n.ready ? "" : " bad"}`}>
          <span>${n.name}</span><span>${n.ready ? t("vitruvian_cluster.ready") : t("vitruvian_cluster.not_ready")}${n.pressure?.length ? ` · ${n.pressure.join(", ")}` : ""}</span>
        </div>`)}</${Section}>`}
      ${apps.length > 0 && html`<${Section} title=${t("vitruvian_cluster.apps_attention")}>
        ${apps.map((a) => html`<div key=${a.name} class="vcs-item bad">
          <span>${a.name}${a.namespace ? ` · ${a.namespace}` : ""}</span><span>${a.health} · ${a.sync}</span>
        </div>`)}</${Section}>`}
      ${pods.length > 0 && html`<${Section} title=${t("vitruvian_cluster.failing_pods")}>
        ${pods.map((p, i) => html`<div key=${`${p.namespace}/${p.name}/${i}`} class="vcs-item bad">
          <span>${p.name ? `${p.namespace}/${p.name}` : t("vitruvian_cluster.hidden")}</span><span>${p.reason}${p.restarts > 0 ? ` · ${t("vitruvian_cluster.n_restarts", { n: p.restarts })}` : ""}</span>
        </div>`)}</${Section}>`}
      ${alerts.length > 0 && html`<${Section} title=${t("vitruvian_cluster.alerts")}>
        ${alerts.map((a, i) => html`<div key=${`${a.name}/${i}`} class="vcs-item bad">
          <span>${a.name}${a.summary ? ` · ${a.summary}` : ""}</span><span>${a.severity}</span>
        </div>`)}</${Section}>`}
    </div>`;
}

registerWidget("vitruvian_cluster.health", ClusterWidget);
