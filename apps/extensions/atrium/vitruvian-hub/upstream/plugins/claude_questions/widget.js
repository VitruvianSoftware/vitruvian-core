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

const { html, hooks, state, registerWidget, Key, Empty, TextField, t, sound } = window.DashHub;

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

function Question({ q, onAnswered }) {
  const [note, setNote] = hooks.useState(null);
  const sending = hooks.useRef(false);
  hooks.useLayoutEffect(() => { Shown.at = performance.now(); }, [q.id]);
  useBusyWhileTouched(q);
  // One processor per question: the helper sends a fresh surface for each, and
  // its id is the question id, which is also what the answer names.
  const surface = hooks.useMemo(() => {
    const processor = new A2UI.MessageProcessor([A2UI.basicCatalog], async (action) => {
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
    });
    try {
      processor.processMessages(q.a2ui);
      const model = processor.getSurface(q.id);
      return { processor, resolver: model && new A2UI.NodeResolver(model, model.defaultCatalog) };
    } catch (e) {
      console.error("claude_questions: the helper's screen did not load", e);
      return { processor, resolver: null };
    }
  }, [q.id]);
  hooks.useEffect(() => () => { surface.resolver?.dispose(); surface.processor.dispose(); }, [surface]);
  const root = useSignal(surface.resolver?.rootNode);
  if (!root) return html`<div class="cq-unsupported">${t("claude_questions.unsupported")}</div>`;
  return html`<div class="cq-question"><${TimeLeft} q=${q} /><${Node} node=${root} />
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

registerWidget("claude_questions.card", Card);
