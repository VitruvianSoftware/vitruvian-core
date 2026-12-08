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

// Claude Code's questions, drawn from the A2UI screens the Vitruvian Remote helper
// builds (the same ones the phone draws). The A2UI core (a2ui-core.js, bundled
// from @a2ui/web_core) parses and checks the messages, holds what the fields
// write, and resolves each button's action context; this file only draws the
// basic catalog's components with DashHub's own controls, so a text field opens
// DashHub's on-screen keyboard on a Cast display.
import * as A2UI from "./a2ui-core.js";

const DH = (typeof window !== "undefined" && window.DashHub) || {};
const { html, hooks, state, registerWidget, Key, Empty, TextField } = DH;
const t = DH.t || ((key, vars) => (vars && "label" in vars ? `${key}: ${vars.label}` : key));
const sound = DH.sound || (() => {});

// Actions that let Claude go ahead (run a tool, start on a plan) take two taps on
// a display: the first only arms the button. A tap that wakes a dimmed screen, or
// lands as a new card appears, must never approve anything.
const NEEDS_SECOND_TAP = new Set(["approve"]);
const ARMED_FOR_MS = 4000;
// Taps on a card's buttons in its first moment are ignored: a tap meant for the
// card that just went can land on the one that replaced it.
const SETTLE_MS = 800;
// Forms and links move to the Mac when their window ends. While someone is
// touching the screen, the helper is told so (at most this often) and holds them.
const BUSY_EVERY_MS = 15000;
const BUSY_KINDS = new Set(["form", "link"]);
// "Moved to the Mac" stays up until someone touches the screen or another
// question arrives, so it is still there when someone walks over (on a real Nest
// Hub an 8-second notice was gone before anyone looked), but never past this.
const NOTICE_MAX_MS = 30 * 60 * 1000;

export const VITRUVIAN_TRUST_CATALOG_ID = "https://vitruviansoftware.dev/a2ui/catalog/v1";

export const VITRUVIAN_TRUST_COMPONENT_SPECS = Object.freeze({
  VColumn: { required: ["children"], optional: ["gap", "align"] },
  VRow: { required: ["children"], optional: ["gap", "align", "wrap"] },
  VCard: { required: [], optional: ["child", "children", "kicker", "title", "meta", "surface", "live"] },
  VText: { required: ["text"], optional: ["variant", "dim"] },
  VStatus: { required: ["signal", "text"], optional: ["label"] },
  VMetric: { required: ["label", "value"], optional: ["delta", "down"] },
  VMeter: { required: ["value"], optional: ["tone", "label"] },
  VSegBar: { required: ["total", "filled"], optional: ["warn"] },
  VTag: { required: ["text"], optional: ["tone"] },
  VBanner: { required: ["label", "body"], optional: ["tone"] },
  VKeyValue: { required: ["items"], optional: [] },
  VCode: { required: ["code"], optional: ["title", "copyable"] },
  VTerminal: { required: ["lines"], optional: ["title", "framed", "cursor"] },
  VActionRow: { required: ["actions"], optional: ["gap"] },
});

const TRUST_SPACE_MAP = Object.freeze({
  s1: "3px",
  s2: "5px",
  s3: "8px",
  s4: "13px",
  s5: "21px",
  s6: "34px",
});
const FORBIDDEN_POINTER_KEYS = new Set(["__proto__", "constructor", "prototype"]);
const TRUST_SIGNALS = new Set(["ok", "warn", "crit", "run", "idle"]);
const TRUST_TAG_TONES = new Set(["accent", "sanguine", "neutral", "outline", "ok", "warn"]);
const TRUST_BANNER_TONES = new Set(["info", "warn", "err"]);
const TRUST_METER_TONES = new Set(["default", "warn", "crit"]);
const TRUST_TERM_KINDS = new Set(["cmd", "out", "ok", "warn", "err"]);
const TRUST_ACTION_VARIANTS = new Set(["primary", "secondary", "ghost", "danger"]);
const TRUST_TEXT_VARIANTS = new Set(["h1", "h2", "h3", "body", "caption", "label", "mono"]);
const TRUST_TERM_PREFIX = Object.freeze({
  cmd: "$",
  ok: "✓",
  warn: "!",
  err: "×",
  out: " ",
});
const MAX_SEGBAR_SEGMENTS = 128;

export function detectCatalogId(messages) {
  if (!Array.isArray(messages)) return "";
  for (const msg of messages) {
    if (msg && typeof msg === "object" && msg.createSurface && typeof msg.createSurface === "object") {
      return typeof msg.createSurface.catalogId === "string" ? msg.createSurface.catalogId : "";
    }
  }
  return "";
}

function trustSpace(token, fallback = "s3") {
  if (typeof token === "string" && Object.prototype.hasOwnProperty.call(TRUST_SPACE_MAP, token)) {
    return TRUST_SPACE_MAP[token];
  }
  return TRUST_SPACE_MAP[fallback];
}

export function resolveTrustPath(path, dataModel) {
  if (!dataModel || typeof dataModel !== "object" || typeof path !== "string") return undefined;
  if (path === "" || path === "/") return dataModel;
  if (!path.startsWith("/")) return undefined;
  const segments = path.slice(1).split("/").map((s) => s.replace(/~1/g, "/").replace(/~0/g, "~"));
  let current = dataModel;
  for (const segment of segments) {
    if (FORBIDDEN_POINTER_KEYS.has(segment)) return undefined;
    if (current === null || typeof current !== "object") return undefined;
    if (Array.isArray(current)) {
      if (!/^\d+$/.test(segment)) return undefined;
      const idx = Number(segment);
      if (idx < 0 || idx >= current.length) return undefined;
      current = current[idx];
    } else {
      if (!Object.prototype.hasOwnProperty.call(current, segment)) return undefined;
      current = current[segment];
    }
  }
  return current;
}

export function resolveTrustValue(raw, dataModel, fallback) {
  if (raw === undefined || raw === null) return fallback;
  if (typeof raw === "object" && !Array.isArray(raw)) {
    if ("path" in raw && typeof raw.path === "string") {
      const resolved = resolveTrustPath(raw.path, dataModel);
      return resolved === undefined ? fallback : resolved;
    }
    if ("literal" in raw) {
      return raw.literal !== undefined && raw.literal !== null ? raw.literal : fallback;
    }
  }
  return raw;
}

export function resolveTrustActionContext(value, dataModel, depth = 0) {
  if (depth > 16 || value === null || value === undefined) return value;
  if (Array.isArray(value)) {
    return value.map((item) => resolveTrustActionContext(item, dataModel, depth + 1));
  }
  if (typeof value === "object") {
    if ("path" in value && typeof value.path === "string") {
      return resolveTrustPath(value.path, dataModel);
    }
    if ("literal" in value && Object.keys(value).length === 1) {
      return value.literal;
    }
    const out = {};
    for (const [k, v] of Object.entries(value)) {
      if (FORBIDDEN_POINTER_KEYS.has(k)) continue;
      out[k] = resolveTrustActionContext(v, dataModel, depth + 1);
    }
    return out;
  }
  return value;
}

function getTrustNodeProps(node) {
  if (node && typeof node.props === "object" && node.props !== null && !Array.isArray(node.props)) {
    return node.props;
  }
  const props = {};
  if (!node || typeof node !== "object") return props;
  for (const [key, value] of Object.entries(node)) {
    if (key === "id" || key === "component" || key === "type") continue;
    props[key] = value;
  }
  return props;
}

function getTrustNodeType(node) {
  if (node && typeof node.component === "string") return node.component;
  if (node && typeof node.type === "string") return node.type;
  return "";
}

export function validateTrustComponent(node) {
  const type = getTrustNodeType(node);
  if (!type || !Object.prototype.hasOwnProperty.call(VITRUVIAN_TRUST_COMPONENT_SPECS, type)) {
    return { valid: false, type, errors: [`Unsupported A2UI component type: "${type || "<missing>"}"`] };
  }
  const spec = VITRUVIAN_TRUST_COMPONENT_SPECS[type];
  const props = getTrustNodeProps(node);
  const errors = [];
  for (const req of spec.required) {
    if (!Object.prototype.hasOwnProperty.call(props, req) || props[req] === undefined || props[req] === null) {
      errors.push(`Component "${type}" (id="${node?.id ?? ""}") is missing required prop "${req}"`);
    }
  }
  return { valid: errors.length === 0, type, errors };
}

function setDataModelPath(root, path, value) {
  const safeClone = (v) => (v === undefined ? undefined : JSON.parse(JSON.stringify(v)));
  if (!path || path === "/") {
    return value && typeof value === "object" && !Array.isArray(value) ? safeClone(value) : {};
  }
  if (!path.startsWith("/")) return root;
  const segments = path.slice(1).split("/").map((s) => s.replace(/~1/g, "/").replace(/~0/g, "~"));
  for (const seg of segments) {
    if (FORBIDDEN_POINTER_KEYS.has(seg)) return root;
  }
  const next = root && typeof root === "object" ? { ...root } : {};
  let cursor = next;
  for (let i = 0; i < segments.length - 1; i++) {
    const seg = segments[i];
    const existing = Object.prototype.hasOwnProperty.call(cursor, seg) ? cursor[seg] : undefined;
    cursor[seg] = existing && typeof existing === "object" && !Array.isArray(existing) ? { ...existing } : {};
    cursor = cursor[seg];
  }
  cursor[segments[segments.length - 1]] = safeClone(value);
  return next;
}

export function processTrustSurfaceMessages(messages, expectedSurfaceId) {
  if (!Array.isArray(messages)) return null;
  let surface = null;
  for (const msg of messages) {
    if (!msg || typeof msg !== "object") continue;
    if (msg.createSurface && typeof msg.createSurface === "object") {
      const cs = msg.createSurface;
      if (expectedSurfaceId && cs.surfaceId !== expectedSurfaceId) continue;
      surface = {
        surfaceId: typeof cs.surfaceId === "string" ? cs.surfaceId : String(expectedSurfaceId || ""),
        catalogId: typeof cs.catalogId === "string" ? cs.catalogId : "",
        rootId: typeof cs.rootId === "string" ? cs.rootId : undefined,
        dataModel: {},
        components: [],
      };
    } else if (msg.updateDataModel && typeof msg.updateDataModel === "object" && surface) {
      const udm = msg.updateDataModel;
      if (udm.surfaceId && udm.surfaceId !== surface.surfaceId) continue;
      surface.dataModel = setDataModelPath(surface.dataModel, udm.path || "/", udm.value);
    } else if (msg.updateComponents && typeof msg.updateComponents === "object" && surface) {
      const uc = msg.updateComponents;
      if (uc.surfaceId && uc.surfaceId !== surface.surfaceId) continue;
      if (Array.isArray(uc.components)) {
        const byId = new Map();
        for (const existing of surface.components) {
          if (existing && typeof existing.id === "string") byId.set(existing.id, existing);
        }
        for (const comp of uc.components) {
          if (comp && typeof comp.id === "string") byId.set(comp.id, comp);
        }
        surface.components = Array.from(byId.values());
      }
    } else if (msg.deleteSurface && typeof msg.deleteSurface === "object" && surface) {
      if (!msg.deleteSurface.surfaceId || msg.deleteSurface.surfaceId === surface.surfaceId) {
        surface = null;
      }
    }
  }
  return surface;
}

function el(doc, tag, className, text) {
  const node = doc.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined && text !== null) node.textContent = String(text);
  return node;
}

function failClosedNotice(doc, message) {
  const banner = el(doc, "div", "cq-v-banner is-warn");
  banner.setAttribute("role", "status");
  banner.appendChild(el(doc, "div", "cq-v-label", "A2UI Notice"));
  banner.appendChild(el(doc, "div", "cq-v-banner-body", message));
  return banner;
}

export function renderTrustComponent(node, ctx) {
  const { doc, surface, nodeMap, ancestors, onAction, nowMs, shownAt, cleanups } = ctx;
  const validation = validateTrustComponent(node);
  if (!validation.valid) {
    return failClosedNotice(doc, validation.errors.join("; "));
  }
  const type = validation.type;
  const props = getTrustNodeProps(node);
  const dataModel = surface.dataModel;

  const renderChild = (cid) => renderTrustNodeById(cid, { ...ctx, ancestors });

  switch (type) {
    case "VColumn": {
      const col = el(doc, "div", "cq-v-col");
      col.style.gap = trustSpace(props.gap, "s3");
      const align = props.align === "start" ? "flex-start" : props.align === "center" ? "center" : props.align === "end" ? "flex-end" : "stretch";
      col.style.alignItems = align;
      const ids = Array.isArray(props.children) ? props.children.filter((c) => typeof c === "string") : [];
      for (const cid of ids) col.appendChild(renderChild(cid));
      return col;
    }
    case "VRow": {
      const row = el(doc, "div", "cq-v-row");
      row.style.gap = trustSpace(props.gap, "s3");
      row.style.flexWrap = props.wrap ? "wrap" : "nowrap";
      const align = props.align === "start" ? "flex-start" : props.align === "end" ? "flex-end" : props.align === "baseline" ? "baseline" : "center";
      row.style.alignItems = align;
      const ids = Array.isArray(props.children) ? props.children.filter((c) => typeof c === "string") : [];
      for (const cid of ids) row.appendChild(renderChild(cid));
      return row;
    }
    case "VCard": {
      const surf = props.surface === "fill" || props.surface === "glass" ? props.surface : "plate";
      const card = el(doc, "div", `cq-v-card is-${surf}`);
      const kicker = resolveTrustValue(props.kicker, dataModel, "");
      const title = resolveTrustValue(props.title, dataModel, "");
      const meta = resolveTrustValue(props.meta, dataModel, "");
      const live = Boolean(props.live);
      if (live || kicker || title || meta) {
        const head = el(doc, "div", "cq-v-card-head");
        if (live || kicker) {
          const kickerEl = el(doc, "div", "cq-v-card-kicker");
          if (live) {
            const dot = el(doc, "span", "cq-v-status is-run");
            dot.appendChild(el(doc, "span", "cq-v-status-dot"));
            dot.appendChild(el(doc, "span", "cq-v-status-text", "live"));
            kickerEl.appendChild(dot);
          }
          if (kicker) kickerEl.appendChild(el(doc, "span", "", kicker));
          head.appendChild(kickerEl);
        }
        if (title) head.appendChild(el(doc, "div", "cq-v-card-title", title));
        if (meta) head.appendChild(el(doc, "div", "cq-v-card-meta", meta));
        card.appendChild(head);
      }
      const childIds = [];
      if (typeof props.child === "string") childIds.push(props.child);
      if (Array.isArray(props.children)) {
        for (const cid of props.children) {
          if (typeof cid === "string") childIds.push(cid);
        }
      }
      if (childIds.length > 0) {
        const body = el(doc, "div", "cq-v-card-body");
        for (const cid of childIds) body.appendChild(renderChild(cid));
        card.appendChild(body);
      }
      return card;
    }
    case "VText": {
      const text = String(resolveTrustValue(props.text, dataModel, ""));
      const variant = TRUST_TEXT_VARIANTS.has(props.variant) ? props.variant : "body";
      const dim = Boolean(props.dim);
      return el(doc, "div", `cq-v-text is-${variant}${dim ? " is-dim" : ""}`, text);
    }
    case "VStatus": {
      const rawSig = String(resolveTrustValue(props.signal, dataModel, "idle"));
      const signal = TRUST_SIGNALS.has(rawSig) ? rawSig : "idle";
      const text = String(resolveTrustValue(props.text, dataModel, signal)) || signal;
      const a11yLabel = resolveTrustValue(props.label, dataModel, "");
      const wrap = el(doc, "span", `cq-v-status is-${signal}`);
      if (a11yLabel) wrap.setAttribute("aria-label", String(a11yLabel));
      const dot = el(doc, "span", "cq-v-status-dot");
      dot.setAttribute("aria-hidden", "true");
      wrap.appendChild(dot);
      wrap.appendChild(el(doc, "span", "cq-v-status-text", text));
      return wrap;
    }
    case "VMetric": {
      const label = String(resolveTrustValue(props.label, dataModel, ""));
      const value = String(resolveTrustValue(props.value, dataModel, ""));
      const delta = resolveTrustValue(props.delta, dataModel, "");
      const down = Boolean(resolveTrustValue(props.down, dataModel, false));
      const wrap = el(doc, "div", "cq-v-metric");
      wrap.appendChild(el(doc, "div", "cq-v-label", label));
      wrap.appendChild(el(doc, "div", "cq-v-metric-value", value));
      if (delta !== undefined && delta !== null && String(delta) !== "") {
        wrap.appendChild(el(doc, "div", `cq-v-metric-delta${down ? " is-down" : ""}`, String(delta)));
      }
      return wrap;
    }
    case "VMeter": {
      const rawVal = Number(resolveTrustValue(props.value, dataModel, 0));
      const norm = Number.isFinite(rawVal) ? Math.max(0, Math.min(1, rawVal)) : 0;
      const pct = Math.round(norm * 100);
      const rawTone = String(resolveTrustValue(props.tone, dataModel, "default"));
      const tone = TRUST_METER_TONES.has(rawTone) ? rawTone : "default";
      const label = resolveTrustValue(props.label, dataModel, "");
      const wrap = el(doc, "div", "cq-v-meter-wrap");
      if (label) wrap.appendChild(el(doc, "div", "cq-v-label", label));
      const track = el(doc, "div", `cq-v-meter${tone !== "default" ? ` is-${tone}` : ""}`);
      track.setAttribute("role", "meter");
      track.setAttribute("aria-valuemin", "0");
      track.setAttribute("aria-valuemax", "100");
      track.setAttribute("aria-valuenow", String(pct));
      const fill = el(doc, "span", "cq-v-meter-fill");
      fill.style.width = `${pct}%`;
      track.appendChild(fill);
      wrap.appendChild(track);
      return wrap;
    }
    case "VSegBar": {
      const rawTotal = Number(resolveTrustValue(props.total, dataModel, 1));
      const rawFilled = Number(resolveTrustValue(props.filled, dataModel, 0));
      const rawWarn = Number(resolveTrustValue(props.warn, dataModel, 0));
      const total = Number.isFinite(rawTotal) ? Math.min(MAX_SEGBAR_SEGMENTS, Math.max(1, Math.round(rawTotal))) : 1;
      const filled = Number.isFinite(rawFilled) ? Math.max(0, Math.round(rawFilled)) : 0;
      const warn = Number.isFinite(rawWarn) ? Math.max(0, Math.round(rawWarn)) : 0;
      const bar = el(doc, "div", "cq-v-segbar");
      bar.setAttribute("role", "img");
      bar.setAttribute("aria-label", `${Math.min(filled, total)}/${total}`);
      for (let i = 0; i < total; i++) {
        const cls = i < filled ? "on" : i < filled + warn ? "warn" : "";
        bar.appendChild(el(doc, "i", cls));
      }
      return bar;
    }
    case "VTag": {
      const text = String(resolveTrustValue(props.text, dataModel, ""));
      const rawTone = String(resolveTrustValue(props.tone, dataModel, "neutral"));
      const tone = TRUST_TAG_TONES.has(rawTone) ? rawTone : "neutral";
      return el(doc, "span", `cq-v-tag is-${tone}`, text);
    }
    case "VBanner": {
      const rawTone = String(resolveTrustValue(props.tone, dataModel, "info"));
      const tone = TRUST_BANNER_TONES.has(rawTone) ? rawTone : "info";
      const label = String(resolveTrustValue(props.label, dataModel, ""));
      const body = String(resolveTrustValue(props.body, dataModel, ""));
      const banner = el(doc, "div", `cq-v-banner is-${tone}`);
      banner.setAttribute("role", "status");
      banner.appendChild(el(doc, "div", "cq-v-label", label));
      banner.appendChild(el(doc, "div", "cq-v-banner-body", body));
      return banner;
    }
    case "VKeyValue": {
      const rawItems = resolveTrustValue(props.items, dataModel, []);
      const list = el(doc, "dl", "cq-v-kv");
      if (Array.isArray(rawItems)) {
        for (const item of rawItems) {
          if (!item || typeof item !== "object") continue;
          const k = String(resolveTrustValue(item.key, dataModel, ""));
          const v = String(resolveTrustValue(item.value, dataModel, ""));
          const mono = item.mono !== false;
          const row = el(doc, "div", "cq-v-kv-row");
          row.appendChild(el(doc, "dt", "cq-v-kv-key", k));
          row.appendChild(el(doc, "dd", `cq-v-kv-val${mono ? " is-mono" : ""}`, v));
          list.appendChild(row);
        }
      }
      return list;
    }
    case "VCode": {
      const code = String(resolveTrustValue(props.code, dataModel, ""));
      const title = resolveTrustValue(props.title, dataModel, "");
      const copyable = Boolean(props.copyable);
      const wrap = el(doc, "div", "cq-v-code-wrap");
      if (title || copyable) {
        const head = el(doc, "div", "cq-v-code-head");
        head.appendChild(el(doc, "span", "cq-v-label", title || "SNIPPET"));
        if (copyable) {
          const btn = el(doc, "button", "cq-v-copy", "Copy");
          btn.setAttribute("type", "button");
          btn.addEventListener("click", () => {
            if (typeof navigator !== "undefined" && navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
              navigator.clipboard.writeText(code).then(() => { btn.textContent = "Copied"; }).catch(() => {});
            }
          });
          head.appendChild(btn);
        }
        wrap.appendChild(head);
      }
      wrap.appendChild(el(doc, "pre", "cq-v-code", code));
      return wrap;
    }
    case "VTerminal": {
      const title = resolveTrustValue(props.title, dataModel, "");
      const rawLines = resolveTrustValue(props.lines, dataModel, []);
      const framed = props.framed === undefined ? true : Boolean(props.framed);
      const cursor = Boolean(props.cursor);
      const term = el(doc, "div", `cq-v-term${framed ? " is-framed" : ""}`);
      if (title) term.appendChild(el(doc, "div", "cq-v-term-bar", title));
      const body = el(doc, "div", "cq-v-term-body");
      if (Array.isArray(rawLines)) {
        for (const item of rawLines) {
          if (!item || typeof item !== "object") continue;
          const kind = TRUST_TERM_KINDS.has(item.kind) ? item.kind : "out";
          const text = String(resolveTrustValue(item.text, dataModel, ""));
          const line = el(doc, "div", `cq-v-term-line is-${kind}`);
          line.appendChild(el(doc, "span", "cq-v-term-prefix", TRUST_TERM_PREFIX[kind]));
          line.appendChild(el(doc, "span", "cq-v-term-text", text));
          body.appendChild(line);
        }
      }
      if (cursor) {
        const curLine = el(doc, "div", "cq-v-term-line");
        const curSpan = el(doc, "span", "cq-v-term-cursor");
        curSpan.setAttribute("aria-hidden", "true");
        curLine.appendChild(curSpan);
        body.appendChild(curLine);
      }
      term.appendChild(body);
      return term;
    }
    case "VActionRow": {
      const row = el(doc, "div", "cq-v-action-row");
      row.style.gap = trustSpace(props.gap, "s3");
      const actions = Array.isArray(props.actions) ? props.actions : [];
      let armedId = null;
      let armTimer = null;
      const buttons = new Map();

      const clearArm = () => {
        if (armTimer !== null) {
          clearTimeout(armTimer);
          armTimer = null;
        }
        if (armedId && buttons.has(armedId)) {
          const prev = buttons.get(armedId);
          prev.btn.className = prev.baseClass;
          prev.btn.textContent = prev.label;
          prev.btn.setAttribute("aria-pressed", "false");
        }
        armedId = null;
      };
      if (Array.isArray(cleanups)) cleanups.push(clearArm);

      actions.forEach((item, idx) => {
        if (!item || typeof item !== "object" || typeof item.action !== "string" || !item.action) return;
        const actionName = item.action;
        const id = typeof item.id === "string" && item.id ? item.id : `${actionName}-${idx}`;
        const label = String(resolveTrustValue(item.label, dataModel, actionName));
        const confirmTap = Boolean(item.confirmTap) || NEEDS_SECOND_TAP.has(actionName);
        const disabled = Boolean(item.disabled);
        const variant = TRUST_ACTION_VARIANTS.has(item.variant) ? item.variant : "secondary";
        const baseClass = `cq-button cq-v-btn cq-v-btn-${variant}`;
        const btn = el(doc, "button", baseClass, label);
        btn.setAttribute("type", "button");
        btn.setAttribute("data-action", actionName);
        if (confirmTap) btn.setAttribute("aria-pressed", "false");
        if (disabled) btn.disabled = true;
        buttons.set(id, { btn, baseClass, label });

        btn.addEventListener("click", () => {
          if (disabled) return;
          if (shownAt > 0 && nowMs() - shownAt < SETTLE_MS) return;
          if (confirmTap && armedId !== id) {
            clearArm();
            armedId = id;
            const armedLabel = t("claude_questions.tap_again", { label });
            btn.className = `${baseClass} cq-armed`;
            btn.textContent = armedLabel;
            btn.setAttribute("aria-pressed", "true");
            armTimer = setTimeout(() => {
              if (armedId === id) clearArm();
            }, ARMED_FOR_MS);
            return;
          }
          clearArm();
          const resolvedCtx = resolveTrustActionContext(item.context ?? {}, dataModel);
          const safeCtx = resolvedCtx && typeof resolvedCtx === "object" && !Array.isArray(resolvedCtx) ? resolvedCtx : {};
          if (typeof onAction === "function") {
            onAction({
              surfaceId: surface.surfaceId,
              componentId: node.id,
              name: actionName,
              action: actionName,
              context: safeCtx,
            });
          }
        });
        row.appendChild(btn);
      });
      return row;
    }
    default:
      return failClosedNotice(doc, `Unsupported A2UI component: "${type}".`);
  }
}

function renderTrustNodeById(nodeId, ctx) {
  const { doc, nodeMap, ancestors } = ctx;
  if (ancestors.has(nodeId)) {
    return failClosedNotice(doc, `Cyclic A2UI reference detected at "${nodeId}".`);
  }
  const node = nodeMap.get(nodeId);
  if (!node) {
    return failClosedNotice(doc, `Missing A2UI component "${nodeId}".`);
  }
  const nextAncestors = new Set(ancestors);
  nextAncestors.add(nodeId);
  return renderTrustComponent(node, { ...ctx, ancestors: nextAncestors });
}

export function renderTrustSurface(surface, options = {}) {
  const doc = options.doc || (typeof document !== "undefined" ? document : null);
  if (!doc) throw new Error("document is required to render trust surface");
  const rootWrap = el(doc, "div", "cq-v-surface");
  if (!surface || surface.catalogId !== VITRUVIAN_TRUST_CATALOG_ID) {
    rootWrap.appendChild(failClosedNotice(doc, `Unsupported A2UI catalog: "${surface?.catalogId ?? ""}".`));
    return rootWrap;
  }
  const nodeMap = new Map();
  for (const comp of surface.components || []) {
    if (comp && typeof comp.id === "string") nodeMap.set(comp.id, comp);
  }
  const rootId = surface.rootId ?? (nodeMap.has("root") ? "root" : surface.components?.[0]?.id);
  if (!rootId || !nodeMap.has(rootId)) {
    rootWrap.appendChild(failClosedNotice(doc, "A2UI surface has no root component."));
    return rootWrap;
  }
  const nowMs = options.nowMs || (() => (typeof performance !== "undefined" ? performance.now() : Date.now()));
  const shownAt = options.shownAt ?? 0;
  const cleanups = options.cleanups || [];
  rootWrap.appendChild(
    renderTrustNodeById(rootId, {
      doc,
      surface,
      nodeMap,
      ancestors: new Set(),
      onAction: options.onAction,
      nowMs,
      shownAt,
      cleanups,
    })
  );
  return rootWrap;
}

// The value inside a resolved A2UI prop: a binding carries `.value`, a literal is itself.
const val = (p) => (p && typeof p === "object" && "value" in p ? p.value : p);

// Re-renders when an A2UI signal changes. The core has its own signals, so
// Preact does not see them by itself.
function useSignal(sig) {
  const [, bump] = hooks.useReducer((n) => n + 1, 0);
  hooks.useEffect(() => (sig ? A2UI.effect(() => { A2UI.getValue(sig); bump(); }) : undefined), [sig]);
  return sig ? A2UI.peekValue(sig) : undefined;
}

function useTick(ms) {
  const [, bump] = hooks.useReducer((n) => n + 1, 0);
  hooks.useEffect(() => {
    const id = setInterval(bump, ms);
    return () => clearInterval(id);
  }, [ms]);
}

// When the card on screen appeared, so its buttons can ignore the first moment.
const Shown = { at: 0 };

// The action a Button sends, from the screen as the helper wrote it.
const actionName = (node) => node?.context?.componentModel?.properties?.action?.event?.name ?? "";

const Nodes = ({ list }) => (Array.isArray(list) ? list.map((n) => html`<${Node} key=${n?.id} node=${n} />`) : null);

function Button({ node, props }) {
  const [armed, setArmed] = hooks.useState(false);
  hooks.useEffect(() => {
    if (!armed) return undefined;
    const id = setTimeout(() => setArmed(false), ARMED_FOR_MS);
    return () => clearTimeout(id);
  }, [armed]);
  // The helper labels every button with a Text child; its words name the button.
  const label = A2UI.isComponentNode(props.child) ? val(A2UI.peekValue(props.child.props)?.text) : undefined;
  const careful = NEEDS_SECOND_TAP.has(actionName(node));
  const press = () => {
    if (performance.now() - Shown.at < SETTLE_MS || typeof props.action !== "function") return;
    if (careful && !armed) {
      setArmed(true);
      return;
    }
    setArmed(false);
    props.action();
  };
  const armedLabel = t("claude_questions.tap_again", { label: label ?? "" });
  return html`<${Key} class=${`cq-button cq-${val(props.variant) || "default"}${armed ? " cq-armed" : ""}`}
    label=${armed ? armedLabel : label} onPress=${press}>
    ${armed ? html`<div class="cq-text">${armedLabel}</div>` : html`<${Node} node=${props.child} />`}<//>`;
}

function Node({ node }) {
  const props = useSignal(A2UI.isComponentNode(node) ? node.props : null) ?? {};
  if (!A2UI.isComponentNode(node) || node.state !== "resolved") {
    return html`<div class="cq-unsupported">${t("claude_questions.unsupported")}</div>`;
  }
  switch (node.type) {
    case "Text":
      return html`<div class=${`cq-text cq-${val(props.variant) || "body"}`}>${val(props.text)}</div>`;
    case "Column":
      return html`<div class="cq-column"><${Nodes} list=${props.children} /></div>`;
    case "Row":
      return html`<div class="cq-row"><${Nodes} list=${props.children} /></div>`;
    case "Card":
      return html`<div class="cq-card"><${Node} node=${props.child} /></div>`;
    case "Divider":
      return html`<hr class="cq-divider" />`;
    case "Button":
      return html`<${Button} node=${node} props=${props} />`;
    case "TextField": {
      const field = props.value;
      return html`<label class="cq-field"><span class="cq-label">${val(props.label)}</span>
        <${TextField} value=${val(field) ?? ""} label=${val(props.label)} multiline=${val(props.variant) === "longText"}
          rows=${2} onInput=${(text) => A2UI.isWritable(field) && field.set(text)} /></label>`;
    }
    case "CheckBox": {
      const field = props.value;
      const on = !!val(field);
      return html`<${Key} class=${`cq-check${on ? " on" : ""}`} label=${val(props.label)}
        onPress=${() => A2UI.isWritable(field) && field.set(!on)}><span class="cq-box">${on ? "✓" : ""}</span>${val(props.label)}<//>`;
    }
    case "ChoicePicker": {
      const field = props.value;
      const picked = val(field) ?? [];
      const many = val(props.variant) === "multipleSelection";
      const toggle = (v) => {
        if (!A2UI.isWritable(field)) return;
        field.set(many ? (picked.includes(v) ? picked.filter((x) => x !== v) : [...picked, v]) : [v]);
      };
      return html`<div class="cq-choices" role=${many ? "group" : "radiogroup"}>
        ${val(props.label) && html`<span class="cq-label">${val(props.label)}</span>`}
        ${(val(props.options) ?? []).map((o) => html`<${Key} key=${o.value}
          class=${`cq-choice${picked.includes(o.value) ? " on" : ""}`} onPress=${() => toggle(o.value)}>${val(o.label)}<//>`)}
      </div>`;
    }
    default:
      return html`<div class="cq-unsupported">${t("claude_questions.unsupported")}</div>`;
  }
}

// This screen's key. A Cast display has one in the address Hub cast to it
// (dashhub/screen_key.py); any other screen makes a random one and keeps it in
// this browser. Hub only lets a key answer once the owner paired the screen.
const KEY_STORE = "vitruvian-hub-screen-key";
const randomHex = (bytes) => Array.from(crypto.getRandomValues(new Uint8Array(bytes)), (b) => b.toString(16).padStart(2, "0")).join("");
let memoryKey = null;
function screenKey() {
  const cast = new URLSearchParams(location.search).get("k");
  if (cast) return cast;
  try {
    let key = localStorage.getItem(KEY_STORE);
    if (!/^[0-9a-f]{32,64}$/.test(key || "")) {
      key = randomHex(16);
      localStorage.setItem(KEY_STORE, key);
    }
    return key;
  } catch {
    memoryKey ??= randomHex(16); // no storage: paired until this page reloads
    return memoryKey;
  }
}
const headers = () => ({ "Content-Type": "application/json", "X-Vitruvian-Screen-Key": screenKey() });

// Whether this screen may answer, or is waiting for the owner with a code.
// Asks often while a code is up, now and then otherwise.
const PAIR_POLL_MS = 3000;
const PAIRED_POLL_MS = 20000;
function usePairing() {
  const [status, setStatus] = hooks.useState(null);
  const check = hooks.useCallback(async () => {
    try {
      const r = await fetch("/p/claude_questions/pair", { headers: headers() });
      if (r.ok) setStatus(await r.json());
    } catch { /* offline: keep what we knew */ }
  }, []);
  hooks.useEffect(() => {
    check();
    const id = setInterval(check, status?.pending ? PAIR_POLL_MS : PAIRED_POLL_MS);
    return () => clearInterval(id);
  }, [check, Boolean(status?.pending)]);
  const request = hooks.useCallback(async () => {
    try {
      const r = await fetch("/p/claude_questions/pair", { method: "POST", headers: headers(), body: "{}" });
      const body = await r.json().catch(() => null);
      setStatus(r.ok ? body : { ...(status ?? {}), error: body?.error || t("claude_questions.failed") });
    } catch {
      setStatus({ ...(status ?? {}), error: t("claude_questions.failed") });
    }
  }, [status]);
  return [status, request];
}

const spaced = (code) => `${code.slice(0, 3)} ${code.slice(3)}`;

function PairBanner({ status, request }) {
  useTick(1000);
  if (!status || status.paired) return null;
  if (status.pending) {
    const left = Math.max(0, Math.ceil((Date.parse(status.pending.expires_at) - Date.now()) / 1000));
    return html`<div class="cq-pair" role="status">
      <div>${t("claude_questions.pair_confirm")}</div>
      <div class="cq-code">${spaced(status.pending.code)}</div>
      <div class="cq-time">${t("claude_questions.pair_left", { seconds: left })}</div>
    </div>`;
  }
  if (status.can_pair === false) return null;
  return html`<div class="cq-pair">
    <div>${status.denied ? t("claude_questions.pair_denied") : t("claude_questions.pair_needed")}</div>
    <${Key} class="cq-button cq-primary" label=${t("claude_questions.pair_button")} onPress=${request}>
      <div class="cq-text">${t("claude_questions.pair_button")}</div><//>
    ${status.error && html`<div class="cq-note" role="status">${status.error}</div>`}
  </div>`;
}

async function send(action) {
  const r = await fetch("/p/claude_questions/answer", {
    method: "POST",
    headers: headers(),
    body: JSON.stringify({ id: action.surfaceId, action: { name: action.name, context: action.context ?? {} } }),
  });
  if (r.ok) return { done: true, note: null };
  if (r.status === 404) return { done: false, note: t("claude_questions.gone") };
  const body = await r.json().catch(() => null);
  return { done: false, note: body?.error || t("claude_questions.failed") };
}

// Tells the helper someone is answering this question here, so it waits.
const busy = (id) => fetch("/p/claude_questions/busy", {
  method: "POST",
  headers: headers(),
  body: JSON.stringify({ id }),
}).catch(() => {});

// While a form or link is on screen, any touch (the on-screen keyboard included,
// which opens outside the card) keeps it from moving to the Mac.
function useBusyWhileTouched(q) {
  hooks.useEffect(() => {
    if (!BUSY_KINDS.has(q.kind)) return undefined;
    let last = 0;
    const touched = () => {
      const now = performance.now();
      if (now - last < BUSY_EVERY_MS) return;
      last = now;
      busy(q.id);
    };
    document.addEventListener("pointerdown", touched, true);
    document.addEventListener("keydown", touched, true);
    return () => {
      document.removeEventListener("pointerdown", touched, true);
      document.removeEventListener("keydown", touched, true);
    };
  }, [q.id, q.kind]);
}

function TimeLeft({ q }) {
  useTick(1000);
  const left = Math.ceil((Date.parse(q.expires_at) - Date.now()) / 1000);
  if (!BUSY_KINDS.has(q.kind) || !(left > 0)) return null;
  return html`<div class=${`cq-time${left <= 15 ? " cq-soon" : ""}`} role="timer">
    ${t("claude_questions.time_left", { seconds: left })}</div>`;
}

function TrustSurface({ q, onAction }) {
  const hostRef = hooks.useRef(null);
  const surfaceModel = hooks.useMemo(() => processTrustSurfaceMessages(q.a2ui, q.id), [q.id, q.a2ui]);
  hooks.useEffect(() => {
    const host = hostRef.current;
    if (!host) return undefined;
    while (host.firstChild) host.removeChild(host.firstChild);
    const cleanups = [];
    const dom = renderTrustSurface(surfaceModel, {
      onAction,
      shownAt: Shown.at,
      cleanups,
    });
    host.appendChild(dom);
    return () => {
      for (const fn of cleanups) fn();
      while (host.firstChild) host.removeChild(host.firstChild);
    };
  }, [surfaceModel, onAction]);
  return html`<div class="cq-trust-host" ref=${hostRef} />`;
}

function BasicSurface({ q, onAction }) {
  // One processor per question: the helper sends a fresh surface for each, and
  // its id is the question id, which is also what the answer names.
  const surface = hooks.useMemo(() => {
    const processor = new A2UI.MessageProcessor([A2UI.basicCatalog], onAction);
    try {
      processor.processMessages(q.a2ui);
      const model = processor.getSurface(q.id);
      return { processor, resolver: model && new A2UI.NodeResolver(model, model.defaultCatalog) };
    } catch (e) {
      console.error("claude_questions: the helper's screen did not load", e);
      return { processor, resolver: null };
    }
  }, [q.id, q.a2ui]);
  hooks.useEffect(() => () => { surface.resolver?.dispose(); surface.processor.dispose(); }, [surface]);
  const root = useSignal(surface.resolver?.rootNode);
  if (!root) return html`<div class="cq-unsupported">${t("claude_questions.unsupported")}</div>`;
  return html`<${Node} node=${root} />`;
}

function Question({ q, onAnswered }) {
  const [note, setNote] = hooks.useState(null);
  const sending = hooks.useRef(false);
  hooks.useLayoutEffect(() => { Shown.at = performance.now(); }, [q.id]);
  useBusyWhileTouched(q);
  const handleAction = hooks.useCallback(async (action) => {
    if (sending.current) return;
    sending.current = true;
    setNote(t("claude_questions.sending"));
    try {
      const { done, note } = await send(action);
      if (done) onAnswered(q.id);
      setNote(note);
    } catch {
      setNote(t("claude_questions.failed"));
    } finally {
      sending.current = false;
    }
  }, [q.id, onAnswered]);
  const isTrust = detectCatalogId(q.a2ui) === VITRUVIAN_TRUST_CATALOG_ID;
  return html`<div class="cq-question"><${TimeLeft} q=${q} />
    ${isTrust ? html`<${TrustSurface} q=${q} onAction=${handleAction} />` : html`<${BasicSurface} q=${q} onAction=${handleAction} />`}
    ${note && html`<div class="cq-note" role="status">${note}</div>`}</div>`;
}

// What to say when the question on screen leaves without this screen answering
// it: its time ran out (so Claude Code asks on the Mac), or someone answered it
// elsewhere. Without this the card just vanishes, which looks like it was sent.
function useGoneNotice(first) {
  const shown = hooks.useRef(null);
  const answered = hooks.useRef(new Set());
  const [notice, setNotice] = hooks.useState(null);
  hooks.useEffect(() => {
    const prev = shown.current;
    if (prev && prev.id !== first?.id && !answered.current.has(prev.id)) {
      const timedOut = Date.now() >= Date.parse(prev.expires_at) - 1500;
      setNotice(t(timedOut ? "claude_questions.moved_to_mac" : "claude_questions.answered_elsewhere"));
    }
    shown.current = first ? { id: first.id, expires_at: first.expires_at } : null;
  }, [first?.id, first?.expires_at]);
  hooks.useEffect(() => {
    if (first) setNotice(null);
  }, [first?.id]);
  hooks.useEffect(() => {
    if (!notice) return undefined;
    const clear = () => setNotice(null);
    const id = setTimeout(clear, NOTICE_MAX_MS);
    document.addEventListener("pointerdown", clear, true);
    return () => {
      clearTimeout(id);
      document.removeEventListener("pointerdown", clear, true);
    };
  }, [notice]);
  return [notice, (id) => answered.current.add(id)];
}

// Plays the chosen sound when a question first shows on this screen, and again
// every `repeat` seconds while it waits and nobody touches the screen.
function useChime(first, chime, repeat) {
  const heard = hooks.useRef(new Set());
  hooks.useEffect(() => {
    if (!first || heard.current.has(first.id)) return undefined;
    heard.current.add(first.id);
    if (!chime || chime === "none") return undefined;
    sound(chime);
    if (!(repeat > 0)) return undefined;
    const id = setInterval(() => sound(chime), repeat * 1000);
    const stop = () => clearInterval(id);
    document.addEventListener("pointerdown", stop, true);
    return () => {
      stop();
      document.removeEventListener("pointerdown", stop, true);
    };
  }, [first?.id, chime, repeat]);
}

function Card() {
  const s = state.value.claude_questions;
  const pending = s?.pending ?? [];
  const [notice, markAnswered] = useGoneNotice(pending[0]);
  const [pairing, requestPairing] = usePairing();
  useChime(pending[0], s?.chime, s?.chime_repeat);
  if (!s?.available) {
    return html`<${Empty} icon="bot" title=${t("claude_questions.unavailable")} />`;
  }
  if (!pending.length && s.count) {
    return html`<${Empty} icon="bot" title=${t("claude_questions.view_only", { count: s.count })}
      hint=${t("claude_questions.view_only_hint")} />`;
  }
  const banner = notice && html`<div class="cq-notice" role="status">${notice}</div>`;
  const pair = html`<${PairBanner} status=${pairing} request=${requestPairing} />`;
  if (!pending.length) {
    return banner || (pairing && !pairing.paired && pairing.can_pair !== false)
      ? html`<div class="cq">${banner}${pair}</div>`
      : html`<${Empty} icon="bot" title=${t("claude_questions.nothing_waiting")} hint=${t("claude_questions.nothing_waiting_hint")} />`;
  }
  const [first, ...rest] = pending;
  return html`<div class="cq">
    ${banner}
    ${pair}
    <${Question} key=${first.id} q=${first} onAnswered=${markAnswered} />
    ${rest.length > 0 && html`<div class="cq-more">${t("claude_questions.more", { count: rest.length })}</div>`}
  </div>`;
}

if (typeof registerWidget === "function") {
  registerWidget("claude_questions.card", Card);
}
