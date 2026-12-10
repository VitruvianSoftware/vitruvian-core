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

const CHECK_ICON = { success: "check-circle", failure: "x-circle", pending: "clock", none: "circle" };

function ago(ts, now) {
  if (!ts) return "";
  const minutes = Math.max(0, Math.round((now - ts * 1000) / 60000));
  if (minutes < 1) return t("vitruvian_github.just_now");
  if (minutes < 60) return t("vitruvian_github.n_min_ago", { n: minutes });
  if (minutes < 48 * 60) return t("vitruvian_github.n_h_ago", { n: Math.round(minutes / 60) });
  return t("vitruvian_github.n_d_ago", { n: Math.round(minutes / 1440) });
}

function badge(pr) {
  if (pr.queue) {
    return pr.queue.position != null
      ? t("vitruvian_github.queued_at", { n: pr.queue.position + 1 })
      : t("vitruvian_github.queued");
  }
  if (pr.draft) return t("vitruvian_github.draft");
  if (pr.checks === "failure") return t("vitruvian_github.checks_failing");
  if (pr.merge_state === "DIRTY") return t("vitruvian_github.conflicts");
  if (pr.merge_state === "BEHIND") return t("vitruvian_github.behind");
  if (pr.review_decision === "CHANGES_REQUESTED") return t("vitruvian_github.changes_requested");
  if (pr.review_decision === "APPROVED") return t("vitruvian_github.approved");
  if (pr.checks === "pending") return t("vitruvian_github.checks_running");
  if (pr.merge_state === "CLEAN") return t("vitruvian_github.ready");
  return "";
}

function label(pr) {
  if (pr.redacted) return pr.role === "review" ? t("vitruvian_github.review_requested") : t("vitruvian_github.your_pr");
  return `${pr.repo.split("/").pop()}#${pr.number} · ${pr.title}`;
}

function problem(status) {
  if (status === "missing_cli") return [t("vitruvian_github.missing_cli"), t("vitruvian_github.missing_cli_hint")];
  if (status === "unauthenticated") return [t("vitruvian_github.unauthenticated"), t("vitruvian_github.unauthenticated_hint")];
  if (status === "offline") return [t("vitruvian_github.offline"), t("vitruvian_github.offline_hint")];
  if (status === "error") return [t("vitruvian_github.error"), t("vitruvian_github.error_hint")];
  return null;
}

async function post(name, body) {
  try {
    const res = await fetch(`/p/vitruvian_github/${name}`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body ?? {}),
    });
    return res.ok;
  } catch {
    return false;
  }
}

function Row({ pr, onOpen }) {
  const b = badge(pr);
  return html`
    <div class=${`vg-row vg-${pr.checks}`} role="button" tabIndex="0" onClick=${() => onOpen(pr)}
      onKeyDown=${(e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); onOpen(pr); } }}>
      <${Icon} name=${CHECK_ICON[pr.checks] ?? "circle"} size=${14} />
      <span class="vg-label">${label(pr)}</span>
      ${b && html`<span class="vg-badge">${b}</span>`}
    </div>`;
}

function GitHubWidget({ w }) {
  const data = state.value.vitruvian_github ?? {};
  const issue = problem(data.status);
  if (issue) return html`<${Empty} icon="git-pull-request" title=${issue[0]} hint=${issue[1]} />`;
  const prs = (data.prs ?? []).filter((p) => !w.show || w.show === "all" || p.role === w.show);
  if (!data.status) {
    return html`<${Empty} icon="git-pull-request" title=${t("vitruvian_github.loading")} />`;
  }
  if (!prs.length) {
    return html`<${Empty} icon="git-pull-request" title=${t("vitruvian_github.nothing_open")} hint=${t("vitruvian_github.nothing_open_hint")} />`;
  }
  const open = (pr) => !editing.value && openSheet(PullSheet, { id: pr.id });
  return html`
    <div class="vg">
      <div class="vg-summary">
        <span>${t("vitruvian_github.n_yours", { n: data.authored_count ?? 0 })}</span>
        <span>${t("vitruvian_github.n_to_review", { n: data.review_count ?? 0 })}</span>
        ${data.failing_count > 0 && html`<span class="vg-bad">${t("vitruvian_github.n_failing", { n: data.failing_count })}</span>`}
      </div>
      ${prs.map((pr) => html`<${Row} key=${pr.id} pr=${pr} onOpen=${open} />`)}
    </div>`;
}

function PullSheet({ id }) {
  const data = state.value.vitruvian_github ?? {};
  const pr = (data.prs ?? []).find((p) => p.id === id);
  const [busy, setBusy] = hooks.useState("");
  const [note, setNote] = hooks.useState("");
  const now = Date.now();

  async function act(name, done, failed) {
    setBusy(name);
    const ok = await post(name, { id });
    setNote(ok ? done : failed);
    setBusy("");
  }

  if (!pr) return html`<div class="sheet-body"><${Empty} icon="git-pull-request" title=${t("vitruvian_github.gone")} /></div>`;
  const canAct = !pr.redacted;
  return html`
    <div class="sheet-body vgs">
      <div class="vgs-bar">
        <div>
          <h2 class="sheet-title">${label(pr)}</h2>
          ${!pr.redacted && html`<p class="sheet-sub">${pr.repo} · ${pr.author} · ${ago(pr.updated_at, now)}</p>`}
        </div>
        ${canAct && html`
          <button class="vgs-btn" disabled=${!!busy}
            onClick=${() => act("refresh", t("vitruvian_github.refreshed"), t("vitruvian_github.action_failed"))}>
            <${Icon} name="refresh-cw" size=${16} /><span>${t("vitruvian_github.refresh")}</span>
          </button>`}
      </div>
      <dl class="vgs-facts">
        <dt>${t("vitruvian_github.checks")}</dt><dd class=${`vg-${pr.checks}`}>${t(`vitruvian_github.checks_${pr.checks}`)}</dd>
        <dt>${t("vitruvian_github.merge_state")}</dt><dd>${pr.merge_state}</dd>
        ${pr.queue && html`<dt>${t("vitruvian_github.merge_queue")}</dt><dd>${pr.queue.state}${pr.queue.position != null ? ` · ${t("vitruvian_github.queued_at", { n: pr.queue.position + 1 })}` : ""}</dd>`}
        ${pr.review_decision && html`<dt>${t("vitruvian_github.review")}</dt><dd>${pr.review_decision}</dd>`}
      </dl>
      ${(pr.failing ?? []).length > 0 && html`
        <ul class="vgs-failing">
          ${pr.failing.map((f) => html`<li key=${f.name}>${f.name}</li>`)}
        </ul>`}
      ${canAct && html`
        <div class="vgs-actions">
          <button class="vgs-btn" disabled=${!!busy || !pr.url}
            onClick=${() => act("open", t("vitruvian_github.opened"), t("vitruvian_github.action_failed"))}>
            <${Icon} name="external-link" size=${16} /><span>${t("vitruvian_github.open_on_mac")}</span>
          </button>
          ${pr.failed_run_id && html`
            <button class="vgs-btn vgs-warn" disabled=${!!busy}
              onClick=${() => act("rerun", t("vitruvian_github.rerun_started"), t("vitruvian_github.action_failed"))}>
              <${Icon} name="rotate-ccw" size=${16} /><span>${busy === "rerun" ? t("vitruvian_github.rerunning") : t("vitruvian_github.rerun_failed")}</span>
            </button>`}
        </div>`}
      ${note && html`<p class="vgs-note">${note}</p>`}
    </div>`;
}

registerWidget("vitruvian_github.prs", GitHubWidget);
