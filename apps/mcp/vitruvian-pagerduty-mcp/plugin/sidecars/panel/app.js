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

/* global window, document, fetch, setTimeout, clearTimeout, Node, URL */

// Dashboard for PagerDuty incidents. One page, two hosts:
//
//  - the Antigravity sidecar (main.mjs): /preload.js defines window.sidecar,
//    and /api/setup reports capabilities.watcher === true, which reveals the
//    controls that wake an agent conversation;
//  - `pdctl dashboard`: a plain browser tab. There is no window.sidecar and
//    capabilities.watcher is false, so those controls stay hidden.
//
// Everything on screen is built with createElement and text nodes. Incident
// titles, service names, notes and runbook text come from PagerDuty and from
// files on disk, so nothing here ever goes through innerHTML.

const sidecar = window.sidecar;
const $ = (id) => document.getElementById(id);

const REFRESH_MS = 15000;
const PRESENCE_MS = 10000;
const CONFIRM_MS = 6000;
const SNOOZE_CHOICES = [
  [15, "15m"],
  [60, "1h"],
  [240, "4h"],
  [480, "8h"],
];
const STATUS_FILTERS = [
  ["all", "All"],
  ["triggered", "Triggered"],
  ["acknowledged", "Acknowledged"],
  ["snoozed", "Snoozed"],
];
const SCOPE_FILTERS = [
  ["assigned", "Assigned to me"],
  ["oncall", "My on-call"],
  ["all", "Everyone"],
];

const state = {
  setup: null,
  snapshot: null,
  runbooks: null,
  audit: null,
  settings: null,
  watcher: null,
  tab: "incidents",
  status: "all",
  scope: "all",
  busy: new Set(),
  confirming: new Map(),
  drafts: new Map(),
  openTools: new Set(),
};

// --- DOM helpers ------------------------------------------------------------

const PROPS = new Set([
  "value",
  "checked",
  "disabled",
  "hidden",
  "type",
  "placeholder",
  "title",
  "open",
  "min",
  "max",
  "rows",
  "htmlFor",
]);

// Builds an element. String children become text nodes, never markup.
function h(tag, props, ...children) {
  const el = document.createElement(tag);
  for (const [key, val] of Object.entries(props ?? {})) {
    if (val === undefined || val === null || val === false) continue;
    if (key === "class") el.className = val;
    else if (key === "href") {
      const safe = safeUrl(val);
      if (safe) {
        el.setAttribute("href", safe);
        el.setAttribute("target", "_blank");
        el.setAttribute("rel", "noopener noreferrer");
      }
    } else if (key.startsWith("on") && typeof val === "function") {
      el.addEventListener(key.slice(2).toLowerCase(), val);
    } else if (PROPS.has(key)) el[key] = val;
    else el.setAttribute(key, String(val));
  }
  const add = (child) => {
    if (child === null || child === undefined || child === false) return;
    if (Array.isArray(child)) child.forEach(add);
    else if (child instanceof Node) el.appendChild(child);
    else el.appendChild(document.createTextNode(String(child)));
  };
  children.forEach(add);
  return el;
}

// Only http(s) links are ever followed; javascript: and data: are dropped.
function safeUrl(value) {
  try {
    const url = new URL(String(value), window.location.href);
    return url.protocol === "https:" || url.protocol === "http:"
      ? url.href
      : null;
  } catch {
    return null;
  }
}

function ago(value) {
  const ms = typeof value === "number" ? value : Date.parse(value);
  if (!Number.isFinite(ms)) return "";
  const seconds = Math.max(0, Math.round((Date.now() - ms) / 1000));
  if (seconds < 60) return `${seconds}s ago`;
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `${minutes} min ago`;
  const hours = Math.round(minutes / 60);
  if (hours < 48) return `${hours} h ago`;
  return `${Math.round(hours / 24)} d ago`;
}

function until(value) {
  const ms = Date.parse(value);
  if (!Number.isFinite(ms)) return "";
  const minutes = Math.round((ms - Date.now()) / 60000);
  if (minutes <= 0) return "now";
  if (minutes < 60) return `in ${minutes} min`;
  return `in ${Math.round(minutes / 60)} h`;
}

function when(value) {
  const ms = Date.parse(value);
  return Number.isFinite(ms)
    ? new Date(ms).toLocaleString()
    : String(value ?? "");
}

// --- API --------------------------------------------------------------------

async function callApi(path, { method = "GET", body } = {}) {
  const init = { method };
  if (body !== undefined) {
    init.body = JSON.stringify(body);
    init.headers = { "Content-Type": "application/json" };
  }
  const res = sidecar?.fetch
    ? await sidecar.fetch(path, { method, body: init.body })
    : await fetch(path, init);
  const data = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(data.error || `${res.status} ${res.statusText}`);
  return data;
}

const hasWatcher = () => state.setup?.capabilities?.watcher === true;

function banner(text, tone = "error") {
  const el = $("banner");
  if (!text) {
    el.hidden = true;
    return;
  }
  el.textContent = text;
  el.className = tone === "info" ? "banner info" : "banner";
  el.hidden = false;
  if (tone === "info")
    setTimeout(() => el.textContent === text && (el.hidden = true), 5000);
}

// --- Incident helpers -------------------------------------------------------

function namesOf(value) {
  if (value === undefined || value === null) return [];
  if (Array.isArray(value)) return value.flatMap(namesOf);
  if (typeof value === "object") {
    return [value.id, value.name, value.summary, value.email, value.user_name]
      .filter(Boolean)
      .map(String);
  }
  return [String(value)];
}

function me() {
  return namesOf(state.snapshot?.user).map((s) => s.toLowerCase());
}

function isAssignedToMe(incident) {
  const mine = me();
  return namesOf(incident.assigned_to).some((n) =>
    mine.includes(n.toLowerCase()),
  );
}

function isOnCallFor(incident) {
  const policy = namesOf(incident.escalation_policy).map((s) =>
    s.toLowerCase(),
  );
  return (state.snapshot?.oncalls ?? []).some(
    (o) =>
      o.is_me &&
      namesOf(o.escalation_policy)
        .map((s) => s.toLowerCase())
        .some((n) => policy.includes(n)),
  );
}

const isSnoozed = (incident) => Boolean(incident.snoozed_until);

function statusKind(incident) {
  if (isSnoozed(incident)) return "snoozed";
  return incident.status === "acknowledged" ? "acknowledged" : incident.status;
}

function visibleIncidents() {
  const all = state.snapshot?.incidents ?? [];
  return all.filter((incident) => {
    if (incident.status === "resolved") return false;
    if (state.status !== "all" && statusKind(incident) !== state.status)
      return false;
    if (state.scope === "assigned" && !isAssignedToMe(incident)) return false;
    if (state.scope === "oncall" && !isOnCallFor(incident)) return false;
    return true;
  });
}

// Runbook badge: `Auto-SRE` only when the agent would act on its own.
function runbookBadge(incident) {
  const rb = incident.matched_runbook;
  if (!rb) {
    return h(
      "span",
      {
        class: "badge wait",
        title:
          "No runbook matches: an agent diagnoses read-only and drafts one",
      },
      "No runbook",
    );
  }
  const label = `Runbook: ${rb.title || rb.id}`;
  if (
    rb.autonomy === "confirm" ||
    incident.autonomy_mode === "human_in_the_loop"
  ) {
    return h("span", { class: "badge run", title: label }, "Runbook (confirm)");
  }
  return h("span", { class: "badge good", title: label }, "Auto-SRE");
}

// --- Actions ----------------------------------------------------------------

async function act(incident, action, extra = {}) {
  const key = `${incident.id}:${action}`;
  if (state.busy.has(key)) return;
  state.busy.add(key);
  render();
  try {
    await callApi("/api/action", {
      method: "POST",
      body: { action, incident_id: incident.id, ...extra },
    });
    banner(`${action} done for ${incident.id}`, "info");
    state.confirming.delete(incident.id);
    for (const k of [...state.drafts.keys()]) {
      if (k.startsWith(`${incident.id}:`)) state.drafts.delete(k);
    }
    await loadSnapshot(true);
  } catch (err) {
    banner(`${action} failed: ${err.message}`);
  } finally {
    state.busy.delete(key);
    render();
  }
}

function startConfirm(incident) {
  clearTimeout(state.confirming.get(incident.id));
  state.confirming.set(
    incident.id,
    setTimeout(() => {
      state.confirming.delete(incident.id);
      render();
    }, CONFIRM_MS),
  );
  render();
}

function cancelConfirm(incident) {
  clearTimeout(state.confirming.get(incident.id));
  state.confirming.delete(incident.id);
  render();
}

async function investigate(incident) {
  try {
    const conversation = sidecar?.conversationId;
    if (conversation && !state.watcher?.settings?.conversation_id) {
      await bind(conversation);
    }
    const res = await callApi("/api/wake-now", {
      method: "POST",
      body: { incident_id: incident.id },
    });
    banner(
      res.sent > 0
        ? `Sent ${incident.id} to the agent.`
        : "Nothing was sent. Bind a conversation first.",
      res.sent > 0 ? "info" : "error",
    );
    await loadWatcher();
  } catch (err) {
    banner(`Could not wake the agent: ${err.message}`);
  }
  render();
}

async function bind(conversationId) {
  const res = await callApi("/api/bind", {
    method: "POST",
    body: { conversation_id: conversationId || null },
  });
  state.watcher = res;
  render();
}

// --- Incidents tab ----------------------------------------------------------

function draft(id, name) {
  return state.drafts.get(`${id}:${name}`) ?? "";
}

function toolDetails(incident, name, summary, ...body) {
  const key = `${incident.id}:${name}`;
  return h(
    "details",
    {
      class: "tool",
      open: state.openTools.has(key),
      onToggle: (e) => {
        if (e.target.open) state.openTools.add(key);
        else state.openTools.delete(key);
      },
    },
    h("summary", {}, summary),
    ...body,
  );
}

function renderActions(incident) {
  const busy = (a) => state.busy.has(`${incident.id}:${a}`);
  const confirming = state.confirming.has(incident.id);
  const triggered = incident.status === "triggered";

  const snooze = h(
    "span",
    { class: "snooze", role: "group", "aria-label": "Snooze" },
    h("span", { class: "label" }, "Snooze"),
    SNOOZE_CHOICES.map(([minutes, label]) =>
      h(
        "button",
        {
          type: "button",
          class: "secondary compact",
          disabled: busy("snooze"),
          title: `Snooze for ${label}`,
          onClick: () => act(incident, "snooze", { minutes }),
        },
        label,
      ),
    ),
  );

  const resolve = confirming
    ? [
        h(
          "button",
          {
            type: "button",
            class: "danger",
            disabled: busy("resolve"),
            onClick: () => act(incident, "resolve"),
          },
          "Confirm resolve",
        ),
        h(
          "button",
          {
            type: "button",
            class: "secondary",
            onClick: () => cancelConfirm(incident),
          },
          "Cancel",
        ),
      ]
    : h(
        "button",
        {
          type: "button",
          class: "secondary",
          disabled: busy("resolve"),
          onClick: () => startConfirm(incident),
        },
        "Resolve",
      );

  const noteField = h("textarea", {
    rows: 2,
    placeholder: "Note for the incident timeline",
    value: draft(incident.id, "note"),
    "aria-label": "Note",
    onInput: (e) => state.drafts.set(`${incident.id}:note`, e.target.value),
  });
  const noteForm = toolDetails(
    incident,
    "note",
    "Add note",
    h(
      "div",
      { class: "tool-form" },
      noteField,
      h(
        "div",
        { class: "row" },
        h(
          "button",
          {
            type: "button",
            disabled: busy("note"),
            onClick: () => {
              const note = noteField.value.trim();
              if (note) act(incident, "note", { note });
            },
          },
          "Add note",
        ),
      ),
    ),
  );

  const levelField = h("input", {
    type: "number",
    min: 1,
    max: 10,
    value: draft(incident.id, "level") || "2",
    "aria-label": "Escalation level",
    onInput: (e) => state.drafts.set(`${incident.id}:level`, e.target.value),
  });
  const userField = h("input", {
    type: "text",
    placeholder: "PagerDuty user ID (e.g. P1ABC23)",
    value: draft(incident.id, "user"),
    "aria-label": "User ID to reassign to",
    onInput: (e) => state.drafts.set(`${incident.id}:user`, e.target.value),
  });
  const escalate = toolDetails(
    incident,
    "escalate",
    "Escalate / Reassign",
    h(
      "div",
      { class: "tool-form" },
      h(
        "div",
        { class: "row" },
        h("label", { class: "small muted" }, "Escalate to level"),
        levelField,
        h(
          "button",
          {
            type: "button",
            class: "secondary",
            disabled: busy("escalate"),
            onClick: () =>
              act(incident, "escalate", {
                level: Number(levelField.value) || 2,
              }),
          },
          "Escalate",
        ),
      ),
      h(
        "div",
        { class: "row" },
        userField,
        h(
          "button",
          {
            type: "button",
            class: "secondary",
            disabled: busy("reassign"),
            onClick: () => {
              const user_id = userField.value.trim();
              if (user_id) act(incident, "reassign", { user_id });
            },
          },
          "Reassign",
        ),
      ),
    ),
  );

  return h(
    "div",
    {},
    h(
      "div",
      { class: "actions" },
      triggered
        ? h(
            "button",
            {
              type: "button",
              disabled: busy("ack"),
              onClick: () => act(incident, "ack"),
            },
            "Acknowledge",
          )
        : null,
      snooze,
      resolve,
      hasWatcher()
        ? h(
            "button",
            {
              type: "button",
              class: "secondary",
              title: "Hand this incident to the bound agent conversation",
              onClick: () => investigate(incident),
            },
            "Investigate with Agent",
          )
        : null,
    ),
    noteForm,
    escalate,
  );
}

function renderIncident(incident) {
  const urgency = incident.urgency === "high" ? "high" : "low";
  const kind = statusKind(incident);
  const tone =
    kind === "triggered" ? "bad" : kind === "snoozed" ? "done" : "run";
  const serviceName = namesOf(incident.service?.name ?? incident.service)[0];
  const assigned = namesOf(incident.assigned_to).filter(
    (n) => !/^P[A-Z0-9]{5,}$/.test(n),
  );
  return h(
    "article",
    { class: `card sev-${urgency}` },
    h(
      "div",
      { class: "card-header" },
      h(
        incident.html_url ? "a" : "span",
        { class: "title", href: incident.html_url },
        `${incident.incident_number ? `#${incident.incident_number} ` : ""}${incident.title ?? incident.id}`,
      ),
      h(
        "div",
        { class: "card-badges" },
        h(
          "span",
          { class: `badge ${urgency === "high" ? "bad" : "wait"}` },
          urgency === "high" ? "High urgency" : "Low urgency",
        ),
        h("span", { class: `badge ${tone}` }, kind),
        runbookBadge(incident),
      ),
    ),
    h(
      "p",
      { class: "muted small" },
      [
        serviceName ? `Service: ${serviceName}` : null,
        assigned.length ? `Assigned: ${assigned.join(", ")}` : "Unassigned",
        incident.created_at ? `Opened ${ago(incident.created_at)}` : null,
        isSnoozed(incident)
          ? `Snoozed until ${until(incident.snoozed_until)}`
          : null,
        incident.id,
      ]
        .filter(Boolean)
        .join(" · "),
    ),
    renderActions(incident),
  );
}

function filterGroup(host, choices, current, onPick) {
  host.replaceChildren(
    ...choices.map(([value, label]) =>
      h(
        "button",
        {
          type: "button",
          class: "secondary chip",
          "aria-pressed": String(value === current),
          onClick: () => onPick(value),
        },
        label,
      ),
    ),
  );
}

function renderIncidents() {
  filterGroup($("filter-status"), STATUS_FILTERS, state.status, (v) => {
    state.status = v;
    render();
  });
  filterGroup($("filter-scope"), SCOPE_FILTERS, state.scope, (v) => {
    state.scope = v;
    render();
  });
  const shown = visibleIncidents();
  const host = $("incidents");
  if (!state.snapshot) {
    host.replaceChildren(
      h("p", { class: "muted empty" }, "Loading incidents…"),
    );
    return;
  }
  host.replaceChildren(
    ...(shown.length
      ? shown.map(renderIncident)
      : [
          h(
            "p",
            { class: "muted empty" },
            "No incidents match these filters. All quiet.",
          ),
        ]),
  );
}

// --- Services, on-call ------------------------------------------------------

function renderServices() {
  const services = state.snapshot?.services ?? [];
  const host = $("services");
  if (!services.length) {
    host.replaceChildren(
      h("p", { class: "muted empty" }, "No services reported."),
    );
    return;
  }
  host.replaceChildren(
    h(
      "table",
      { class: "grid" },
      h(
        "thead",
        {},
        h(
          "tr",
          {},
          ["Service", "Health", "Open incidents"].map((t) => h("th", {}, t)),
        ),
      ),
      h(
        "tbody",
        {},
        services.map((svc) => {
          const open = Number(svc.open_incidents) || 0;
          const health = String(svc.status ?? (open ? "triggered" : "active"));
          const tone =
            open > 0 || /critical|major|disabled/.test(health)
              ? "bad"
              : /warning|maintenance/.test(health)
                ? "wait"
                : "good";
          return h(
            "tr",
            {},
            h(
              "td",
              {},
              h(
                svc.html_url ? "a" : "span",
                { class: "title", href: svc.html_url },
                svc.name ?? svc.id,
              ),
            ),
            h("td", {}, h("span", { class: `badge ${tone}` }, health)),
            h("td", {}, String(open)),
          );
        }),
      ),
    ),
  );
}

function renderOnCall() {
  const oncalls = state.snapshot?.oncalls ?? [];
  const host = $("oncall");
  if (!oncalls.length) {
    host.replaceChildren(
      h("p", { class: "muted empty" }, "No active on-call shifts found."),
    );
    return;
  }
  const mine = oncalls.filter((o) => o.is_me);
  host.replaceChildren(
    h(
      "p",
      { class: "muted small" },
      mine.length
        ? `You are on call for ${mine.length} schedule${mine.length === 1 ? "" : "s"}.`
        : "You are not currently on call.",
    ),
    h(
      "table",
      { class: "grid" },
      h(
        "thead",
        {},
        h(
          "tr",
          {},
          ["Schedule", "On call", "Escalation policy", "Shift"].map((t) =>
            h("th", {}, t),
          ),
        ),
      ),
      h(
        "tbody",
        {},
        oncalls.map((o) =>
          h(
            "tr",
            { class: o.is_me ? "me" : null },
            h("td", {}, o.schedule_name ?? o.schedule_id ?? "—"),
            h("td", {}, [
              o.user_name ?? o.user_id ?? "—",
              o.is_me ? " (you)" : "",
            ]),
            h("td", {}, namesOf(o.escalation_policy)[0] ?? "—"),
            h(
              "td",
              { class: "small" },
              o.start || o.end
                ? `${o.start ? when(o.start) : "?"} to ${o.end ? when(o.end) : "?"}`
                : "—",
            ),
          ),
        ),
      ),
    ),
  );
}

// --- Runbooks & settings ----------------------------------------------------

function kv(rows) {
  return h(
    "dl",
    { class: "kv" },
    rows
      .filter(([, v]) => v !== undefined && v !== null && v !== "")
      .flatMap(([k, v]) => [
        h("dt", {}, k),
        h("dd", {}, Array.isArray(v) ? v.join(", ") || "none" : String(v)),
      ]),
  );
}

function renderWatcherSettings() {
  const w = state.watcher?.settings;
  if (!w) return null;
  const here = sidecar?.conversationId;
  const boundHere = Boolean(here) && w.conversation_id === here;
  const autonomy = h(
    "select",
    {
      "aria-label": "Autonomy mode",
      onChange: (e) => saveWatcher({ autonomy: e.target.value }),
    },
    [
      ["auto", "Autonomous SRE (run matched runbooks, then resolve)"],
      ["confirm", "Human in the loop (diagnose, then ask)"],
    ].map(([v, l]) =>
      h(
        "option",
        { value: v, selected: w.autonomy === v ? "selected" : null },
        l,
      ),
    ),
  );
  if (autonomy.value !== w.autonomy) autonomy.value = w.autonomy;
  const fast = h("input", {
    type: "number",
    min: 10,
    max: 600,
    value: String(w.fast_seconds ?? 30),
    "aria-label": "Busy poll interval",
  });
  const slow = h("input", {
    type: "number",
    min: 30,
    max: 3600,
    value: String(w.slow_seconds ?? 180),
    "aria-label": "Quiet poll interval",
  });
  return h(
    "section",
    { class: "card" },
    h("h2", {}, "Incident watcher"),
    h(
      "div",
      { class: "kv" },
      h("dt", {}, "Autonomy"),
      h("dd", {}, autonomy),
      h("dt", {}, "Poll while busy (s)"),
      h("dd", {}, fast),
      h("dt", {}, "Poll while quiet (s)"),
      h("dd", {}, slow),
      h("dt", {}, "Bound conversation"),
      h(
        "dd",
        {},
        w.conversation_id
          ? boundHere
            ? "This conversation"
            : `Another conversation (${w.conversation_id})`
          : "None",
        " ",
        here && !boundHere
          ? h(
              "button",
              {
                type: "button",
                class: "secondary compact",
                onClick: () => bind(here),
              },
              "Bind this one",
            )
          : null,
        w.conversation_id
          ? h(
              "button",
              {
                type: "button",
                class: "secondary compact",
                onClick: () => bind(null),
              },
              "Unbind",
            )
          : null,
      ),
      h("dt", {}, "Last check"),
      h(
        "dd",
        {},
        state.watcher?.pace?.last_pass_at
          ? ago(state.watcher.pace.last_pass_at)
          : "never",
      ),
      state.watcher?.pace?.last_error ? h("dt", {}, "Last error") : null,
      state.watcher?.pace?.last_error
        ? h("dd", { class: "error" }, state.watcher.pace.last_error)
        : null,
    ),
    h(
      "div",
      { class: "row" },
      h(
        "button",
        {
          type: "button",
          onClick: () =>
            saveWatcher({
              fast_seconds: Number(fast.value),
              slow_seconds: Number(slow.value),
            }),
        },
        "Save intervals",
      ),
    ),
  );
}

function renderSettings() {
  const setup = state.setup ?? {};
  const settings = state.settings ?? {};
  const host = $("settings");
  const runbooks = state.runbooks ?? [];
  const audit = state.audit ?? [];

  const pollField = !hasWatcher()
    ? h("input", {
        type: "number",
        min: 5,
        max: 3600,
        value: String(settings.poll_seconds ?? setup.poll_seconds ?? 30),
        "aria-label": "Poll interval",
      })
    : null;

  host.replaceChildren(
    renderWatcherSettings(),
    h(
      "section",
      { class: "card" },
      h("h2", {}, "Connection"),
      kv([
        ["Configured", setup.configured],
        ["Authenticated", setup.authenticated],
        ["Auth mode", setup.auth_mode],
        ["Region", setup.region ?? settings.region],
        ["Endpoint", setup.endpoint],
        ["User", namesOf(setup.user)[0]],
        ["MCP reachable", setup.mcp_reachable],
        ["Default autonomy", settings.autonomy_default],
        ["Runbook folders", settings.runbook_dirs ?? setup.runbook_dirs],
      ]),
      pollField
        ? h(
            "div",
            { class: "row" },
            h("label", { class: "small muted" }, "Refresh every (s)"),
            pollField,
            h(
              "button",
              {
                type: "button",
                class: "secondary",
                onClick: async () => {
                  try {
                    state.settings = await callApi("/api/settings", {
                      method: "POST",
                      body: { poll_seconds: Number(pollField.value) },
                    });
                    banner("Settings saved.", "info");
                  } catch (err) {
                    banner(`Could not save settings: ${err.message}`);
                  }
                  render();
                },
              },
              "Save",
            ),
          )
        : null,
    ),
    h(
      "section",
      { class: "card" },
      h("h2", {}, `Runbooks (${runbooks.length})`),
      runbooks.length
        ? h(
            "table",
            { class: "grid" },
            h(
              "thead",
              {},
              h(
                "tr",
                {},
                ["Runbook", "Services", "Autonomy", "Source"].map((t) =>
                  h("th", {}, t),
                ),
              ),
            ),
            h(
              "tbody",
              {},
              runbooks.map((rb) =>
                h(
                  "tr",
                  {},
                  h(
                    "td",
                    {},
                    h("div", { class: "title" }, rb.title ?? rb.id),
                    h("div", { class: "muted small" }, rb.path ?? rb.id),
                  ),
                  h("td", {}, namesOf(rb.services).join(", ") || "any"),
                  h(
                    "td",
                    {},
                    h(
                      "span",
                      {
                        class: `badge ${rb.autonomy === "confirm" ? "run" : "good"}`,
                      },
                      rb.autonomy === "confirm" ? "confirm" : "auto",
                    ),
                  ),
                  h("td", {}, rb.source ?? ""),
                ),
              ),
            ),
          )
        : h(
            "p",
            { class: "muted small" },
            "No runbooks yet. After an incident is solved, ask the agent to draft one with pagerduty-runbook-author.",
          ),
    ),
    h(
      "section",
      { class: "card" },
      h("h2", {}, "Recent audit log"),
      audit.length
        ? h(
            "div",
            { class: "log-box" },
            audit
              .map((e) => (typeof e === "string" ? e : JSON.stringify(e)))
              .join("\n"),
          )
        : h("p", { class: "muted small" }, "No audited actions yet."),
    ),
  );
}

async function saveWatcher(patch) {
  try {
    state.watcher = await callApi("/api/watcher-settings", {
      method: "POST",
      body: patch,
    });
    banner("Watcher settings saved.", "info");
  } catch (err) {
    banner(`Could not save settings: ${err.message}`);
  }
  render();
}

// --- Frame ------------------------------------------------------------------

function renderHeader() {
  const watcher = hasWatcher();
  $("watcher-controls").hidden = !watcher;
  $("version").textContent = state.setup?.version
    ? `v${state.setup.version}`
    : "";
  const incidents = (state.snapshot?.incidents ?? []).filter(
    (i) => i.status !== "resolved",
  );
  $("count-incidents").textContent = String(incidents.length);
  const triggered = incidents.filter((i) => i.status === "triggered").length;
  const parts = [];
  if (state.snapshot) {
    parts.push(triggered ? `${triggered} triggered` : "No triggered incidents");
    if (state.snapshot.fetched_at)
      parts.push(`updated ${ago(state.snapshot.fetched_at)}`);
    if (state.snapshot.stale) parts.push("showing cached data");
  }
  $("summary").textContent = parts.join(" · ") || "Loading…";
  if (watcher && state.watcher?.settings) {
    const w = state.watcher.settings;
    $("autowake").checked = w.auto_wake !== false;
    const here = sidecar?.conversationId;
    $("bind").textContent = !w.conversation_id
      ? "Bind conversation"
      : w.conversation_id === here
        ? "Bound to this conversation"
        : "Bound elsewhere: rebind";
    $("bind").disabled = !here || w.conversation_id === here;
    $("wake-now").disabled = !w.conversation_id;
  }
}

function render() {
  renderHeader();
  for (const tab of document.querySelectorAll(".tab")) {
    tab.setAttribute("aria-selected", String(tab.dataset.tab === state.tab));
  }
  for (const name of ["incidents", "services", "oncall", "settings"]) {
    $(`tab-${name}`).hidden = state.tab !== name;
  }
  const snapshotError = state.snapshot?.errors?.length
    ? state.snapshot.errors.join("; ")
    : "";
  if (snapshotError && $("banner").hidden) banner(snapshotError);
  if (state.tab === "incidents") renderIncidents();
  else if (state.tab === "services") renderServices();
  else if (state.tab === "oncall") renderOnCall();
  else if (!settingsHasFocus()) renderSettings();
}

// Re-rendering the settings tab would drop what is being typed into it.
function settingsHasFocus() {
  const active = document.activeElement;
  return Boolean(
    active &&
    $("settings").contains(active) &&
    /INPUT|SELECT|TEXTAREA/.test(active.tagName),
  );
}

function typingInIncidents() {
  const active = document.activeElement;
  return Boolean(
    active &&
    $("incidents").contains(active) &&
    /INPUT|TEXTAREA/.test(active.tagName),
  );
}

// --- Loading ----------------------------------------------------------------

async function loadSnapshot(refresh = false) {
  try {
    state.snapshot = await callApi(
      `/api/snapshot${refresh ? "?refresh=1" : ""}`,
    );
    if (!state.snapshot.errors?.length) banner("");
  } catch (err) {
    banner(`Could not read incidents: ${err.message}`);
  }
}

async function loadWatcher() {
  if (!hasWatcher()) return;
  try {
    state.watcher = await callApi("/api/watcher");
  } catch (err) {
    banner(`Watcher unavailable: ${err.message}`);
  }
}

async function loadExtras() {
  const [runbooks, audit, settings] = await Promise.allSettled([
    callApi("/api/runbooks"),
    callApi("/api/audit?limit=50"),
    callApi("/api/settings"),
  ]);
  if (runbooks.status === "fulfilled")
    state.runbooks = runbooks.value.runbooks ?? runbooks.value ?? [];
  if (audit.status === "fulfilled")
    state.audit = audit.value.entries ?? audit.value ?? [];
  if (settings.status === "fulfilled") state.settings = settings.value;
}

async function refreshAll({ force = false } = {}) {
  await Promise.all([loadSnapshot(force), loadWatcher(), loadExtras()]);
  if (!typingInIncidents()) render();
}

async function boot() {
  try {
    state.setup = await callApi("/api/setup");
  } catch (err) {
    banner(`Setup check failed: ${err.message}`);
    state.setup = {};
  }
  if (state.setup && state.setup.authenticated === false) {
    banner(
      state.setup.configured
        ? "PagerDuty is not signed in. Run `pdctl login` or `pdctl setup --token`."
        : "PagerDuty is not set up. Run `pdctl setup --token` (or `pdctl login`), then `pdctl doctor`.",
    );
  }
  await refreshAll();
  render();
}

// --- Wiring -----------------------------------------------------------------

for (const tab of document.querySelectorAll(".tab")) {
  tab.addEventListener("click", () => {
    state.tab = tab.dataset.tab;
    render();
  });
}
$("refresh").addEventListener("click", async () => {
  await refreshAll({ force: true });
});
$("bind").addEventListener("click", async () => {
  try {
    await bind(sidecar?.conversationId);
  } catch (err) {
    banner(`Could not bind: ${err.message}`);
  }
});
$("autowake").addEventListener("change", (e) =>
  saveWatcher({ auto_wake: e.target.checked }),
);
$("wake-now").addEventListener("click", async () => {
  try {
    const res = await callApi("/api/wake-now", { method: "POST", body: {} });
    banner(
      res.sent > 0
        ? `Sent ${res.sent} incident${res.sent === 1 ? "" : "s"} to the agent.`
        : "No open incidents to send.",
      res.sent > 0 ? "info" : "error",
    );
    await loadWatcher();
  } catch (err) {
    banner(`Could not wake the agent: ${err.message}`);
  }
  render();
});

let refreshTimer = null;
function schedule() {
  clearTimeout(refreshTimer);
  refreshTimer = setTimeout(async () => {
    if (document.visibilityState !== "hidden") await refreshAll();
    schedule();
  }, REFRESH_MS);
}

// While the panel is showing, the watcher polls at its busy pace.
async function presence() {
  if (hasWatcher()) {
    callApi("/api/presence", {
      method: "POST",
      body: { visible: document.visibilityState !== "hidden" },
    }).catch(() => {});
  }
  setTimeout(presence, PRESENCE_MS);
}

document.addEventListener("visibilitychange", () => {
  if (document.visibilityState !== "hidden") refreshAll();
});

boot().then(() => {
  schedule();
  presence();
});
