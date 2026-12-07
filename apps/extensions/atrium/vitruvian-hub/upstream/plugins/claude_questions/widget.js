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

const { html, hooks, state, registerWidget, Key, Empty, TextField, t } = window.DashHub;

// The value inside a resolved A2UI prop: a binding carries `.value`, a literal is itself.
const val = (p) => (p && typeof p === "object" && "value" in p ? p.value : p);

// Re-renders when an A2UI signal changes. The core has its own signals, so
// Preact does not see them by itself.
function useSignal(sig) {
  const [, bump] = hooks.useReducer((n) => n + 1, 0);
  hooks.useEffect(() => (sig ? A2UI.effect(() => { A2UI.getValue(sig); bump(); }) : undefined), [sig]);
  return sig ? A2UI.peekValue(sig) : undefined;
}

const Nodes = ({ list }) => (Array.isArray(list) ? list.map((n) => html`<${Node} key=${n?.id} node=${n} />`) : null);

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
    case "Button": {
      // The helper labels every button with a Text child; its words name the button.
      const label = A2UI.isComponentNode(props.child) ? val(A2UI.peekValue(props.child.props)?.text) : undefined;
      return html`<${Key} class=${`cq-button cq-${val(props.variant) || "default"}`} label=${label}
        onPress=${() => typeof props.action === "function" && props.action()}><${Node} node=${props.child} /><//>`;
    }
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

async function send(action) {
  const r = await fetch("/p/claude_questions/answer", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ id: action.surfaceId, action: { name: action.name, context: action.context ?? {} } }),
  });
  if (r.ok) return null;
  if (r.status === 404) return t("claude_questions.gone");
  const body = await r.json().catch(() => null);
  return body?.error || t("claude_questions.failed");
}

function Question({ q }) {
  const [note, setNote] = hooks.useState(null);
  const sending = hooks.useRef(false);
  // One processor per question: the helper sends a fresh surface for each, and
  // its id is the question id, which is also what the answer names.
  const surface = hooks.useMemo(() => {
    const processor = new A2UI.MessageProcessor([A2UI.basicCatalog], async (action) => {
      if (sending.current) return;
      sending.current = true;
      setNote(t("claude_questions.sending"));
      try {
        setNote(await send(action));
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
  return html`<div class="cq-question"><${Node} node=${root} />${note && html`<div class="cq-note" role="status">${note}</div>`}</div>`;
}

function Card() {
  const s = state.value.claude_questions;
  if (!s?.available) {
    return html`<${Empty} icon="bot" title=${t("claude_questions.unavailable")} />`;
  }
  const pending = s.pending ?? [];
  if (!pending.length && s.count) {
    return html`<${Empty} icon="bot" title=${t("claude_questions.view_only", { count: s.count })}
      hint=${t("claude_questions.view_only_hint")} />`;
  }
  if (!pending.length) {
    return html`<${Empty} icon="bot" title=${t("claude_questions.nothing_waiting")} hint=${t("claude_questions.nothing_waiting_hint")} />`;
  }
  const [first, ...rest] = pending;
  return html`<div class="cq">
    <${Question} key=${first.id} q=${first} />
    ${rest.length > 0 && html`<div class="cq-more">${t("claude_questions.more", { count: rest.length })}</div>`}
  </div>`;
}

registerWidget("claude_questions.card", Card);
