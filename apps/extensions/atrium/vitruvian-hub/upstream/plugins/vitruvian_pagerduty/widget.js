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

function ago(iso, now) {
  const ts = Date.parse(iso || "");
  if (!ts) return "";
  const minutes = Math.max(0, Math.round((now - ts) / 60000));
  if (minutes < 1) return t("vitruvian_pagerduty.just_now");
  if (minutes < 60) return t("vitruvian_pagerduty.n_min_ago", { n: minutes });
  if (minutes < 48 * 60) return t("vitruvian_pagerduty.n_h_ago", { n: Math.round(minutes / 60) });
  return t("vitruvian_pagerduty.n_d_ago", { n: Math.round(minutes / 1440) });
}

function untilText(iso) {
  const ts = Date.parse(iso || "");
  if (!ts) return "";
  const d = new Date(ts);
  return t("vitruvian_pagerduty.until", { when: d.toLocaleString([], { weekday: "short", hour: "2-digit", minute: "2-digit" }) });
}

async function post(name, body) {
  try {
    const r = await fetch(`/p/vitruvian_pagerduty/${name}`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body ?? {}),
    });
    const data = await r.json().catch(() => ({}));
    return r.ok && data.ok !== false ? null : (data.message || t("vitruvian_pagerduty.action_failed"));
  } catch {
    return t("vitruvian_pagerduty.action_failed");
  }
}

function useNow(ms) {
  const [now, setNow] = hooks.useState(Date.now());
  hooks.useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), ms);
    return () => clearInterval(id);
  }, []);
  return now;
}

function Problem({ data }) {
  if (data.error === "missing") {
    return html`<${Empty} icon="siren" title=${t("vitruvian_pagerduty.missing_title")} hint=${t("vitruvian_pagerduty.missing_hint")} />`;
  }
  if (data.error === "unconfigured") {
    const hint = data.setup_command
      ? t("vitruvian_pagerduty.unconfigured_hint_cmd", { cmd: data.setup_command })
      : t("vitruvian_pagerduty.unconfigured_hint");
    return html`<${Empty} icon="siren" title=${t("vitruvian_pagerduty.unconfigured_title")} hint=${hint} />`;
  }
  return html`<${Empty} icon="siren" title=${t("vitruvian_pagerduty.failed_title")} hint=${data.message || t("vitruvian_pagerduty.failed_hint")} />`;
}

function AckButton({ incident }) {
  const [busy, setBusy] = hooks.useState(false);
  const [err, setErr] = hooks.useState(null);
  const ack = async (e) => {
    e.stopPropagation();
    if (editing.value || busy) return;
    setBusy(true);
    setErr(null);
    setErr(await post("ack", { id: incident.id }));
    setBusy(false);
  };
  return html`
    <button class=${`vpd-ack${err ? " err" : ""}`} disabled=${busy} title=${err || t("vitruvian_pagerduty.ack")}
      aria-label=${t("vitruvian_pagerduty.ack_incident", { title: incident.title || incident.number || incident.id })} onClick=${ack}>
      <${Icon} name="check" size=${14} /><span>${busy ? t("vitruvian_pagerduty.acking") : t("vitruvian_pagerduty.ack")}</span>
    </button>`;
}

function IncidentRow({ i, now, canAct }) {
  const label = i.title || t("vitruvian_pagerduty.private_incident");
  const meta = [i.priority, i.service, ago(i.created_at, now)].filter(Boolean).join(" · ");
  return html`
    <li class=${`vpd-inc ${i.status}${i.urgency === "high" ? " high" : ""}`}>
      <span class="vpd-dot" aria-hidden="true" />
      <span class="vpd-title">${label}</span>
      ${canAct && i.status === "triggered" && html`<${AckButton} incident=${i} />`}
      ${i.status === "acknowledged" && html`<span class="vpd-tag">${t("vitruvian_pagerduty.acked")}</span>`}
      ${meta && html`<span class="vpd-meta">${meta}</span>`}
    </li>`;
}

function Counts({ data }) {
  const c = data.counts ?? { triggered: 0, acknowledged: 0 };
  return html`
    <div class="vpd-counts">
      <span class=${`vpd-count trig${c.triggered ? " on" : ""}`}><b>${c.triggered}</b> ${t("vitruvian_pagerduty.triggered")}</span>
      <span class="vpd-count acked"><b>${c.acknowledged}</b> ${t("vitruvian_pagerduty.acknowledged")}</span>
      ${data.me_on_call && html`<span class="vpd-me">${t("vitruvian_pagerduty.you_on_call")}</span>`}
    </div>`;
}

function OnCallList({ rows }) {
  if (!rows?.length) return null;
  return html`
    <ul class="vpd-oncall" aria-label=${t("vitruvian_pagerduty.on_call")}>
      ${rows.map((o, n) => html`
        <li key=${n} class=${o.is_me ? "me" : ""}>
          <${Icon} name="user" size=${13} />
          <span class="vpd-oc-user">${o.user}</span>
          <span class="vpd-oc-meta">${[o.schedule || o.policy, o.level != null ? t("vitruvian_pagerduty.level_n", { n: o.level }) : "", untilText(o.until)].filter(Boolean).join(" · ")}</span>
        </li>`)}
    </ul>`;
}

function PagerDutyWidget({ w }) {
  const data = state.value.vitruvian_pagerduty;
  const now = useNow(60000);
  if (!data) {
    return html`<${Empty} icon="siren" title=${t("vitruvian_pagerduty.loading")} hint=${t("vitruvian_pagerduty.loading_hint")} />`;
  }
  if (data.error) return html`<${Problem} data=${data} />`;
  const canAct = !data.redacted;
  const incidents = (data.incidents ?? []).filter((i) => !w.mine || i.assigned_to_me);
  const open = () => !editing.value && openSheet(PagerDutySheet, {});
  return html`
    <div class="vpd" role="button" tabIndex="0" aria-label=${t("vitruvian_pagerduty.open_details")} onClick=${open}
      onKeyDown=${(e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); open(); } }}>
      <${Counts} data=${data} />
      ${incidents.length
        ? html`<ul class="vpd-list">${incidents.map((i, n) => html`<${IncidentRow} key=${i.id || n} i=${i} now=${now} canAct=${canAct} />`)}</ul>`
        : html`<p class="vpd-calm">${t("vitruvian_pagerduty.all_clear")}</p>`}
      ${w.oncall !== false && html`<${OnCallList} rows=${(data.oncall ?? []).slice(0, 3)} />`}
    </div>`;
}

function PagerDutySheet() {
  const data = state.value.vitruvian_pagerduty ?? {};
  const now = useNow(30000);
  const [busy, setBusy] = hooks.useState(false);
  const [err, setErr] = hooks.useState(null);
  const canAct = !data.redacted;

  async function refresh() {
    setBusy(true);
    setErr(await post("refresh"));
    setBusy(false);
  }

  return html`
    <div class="sheet-body vpds">
      <div class="vpds-bar">
        <div>
          <h2 class="sheet-title">${t("vitruvian_pagerduty.sheet_title")}</h2>
          ${data.fetched_at > 0 && html`<p class="sheet-sub">${t("vitruvian_pagerduty.updated", { when: ago(new Date(data.fetched_at * 1000).toISOString(), now) })}${data.stale ? ` · ${t("vitruvian_pagerduty.stale")}` : ""}</p>`}
        </div>
        ${canAct && html`
          <button class="vpds-refresh" disabled=${busy} onClick=${refresh}>
            <${Icon} name="refresh" size=${16} /><span>${busy ? t("vitruvian_pagerduty.refreshing") : t("vitruvian_pagerduty.refresh")}</span>
          </button>`}
      </div>
      ${err && html`<p class="vpds-err">${err}</p>`}
      ${data.error ? html`<${Problem} data=${data} />` : html`
        <${Counts} data=${data} />
        ${(data.incidents ?? []).length
          ? html`<ul class="vpd-list vpds-list">${data.incidents.map((i, n) => html`
              <${IncidentRow} key=${i.id || n} i=${i} now=${now} canAct=${canAct} />`)}</ul>`
          : html`<p class="vpd-calm">${t("vitruvian_pagerduty.all_clear")}</p>`}
        ${(data.oncall ?? []).length > 0 && html`
          <section class="vpds-section">
            <h3>${t("vitruvian_pagerduty.on_call")}</h3>
            <${OnCallList} rows=${data.oncall} />
          </section>`}
        ${(data.warnings ?? []).map((m, n) => html`<p key=${n} class="vpds-warn">${m}</p>`)}`}
    </div>`;
}

registerWidget("vitruvian_pagerduty.incidents", PagerDutyWidget);
