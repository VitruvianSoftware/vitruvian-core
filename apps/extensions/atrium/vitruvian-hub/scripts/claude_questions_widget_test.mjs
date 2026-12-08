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

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

// Minimal DOM stub so a2ui-core.js and widget.js can be tested without a browser.
class FakeElement {
  constructor(tagName) {
    this.tagName = tagName.toUpperCase();
    this.children = [];
    this.attributes = new Map();
    this.listeners = new Map();
    this.style = {};
    this.className = "";
    this.disabled = false;
    this._textContent = "";
    // Deliberately trap any attempt to write innerHTML.
    Object.defineProperty(this, "innerHTML", {
      get() {
        return "";
      },
      set() {
        throw new Error(
          "innerHTML assignment is forbidden in claude_questions widget",
        );
      },
    });
  }

  get textContent() {
    if (this.children.length === 0) return this._textContent;
    return this._textContent + this.children.map((c) => c.textContent).join("");
  }

  set textContent(val) {
    this._textContent = String(val ?? "");
    this.children = [];
  }

  get firstChild() {
    return this.children[0] ?? null;
  }

  appendChild(child) {
    this.children.push(child);
    return child;
  }

  removeChild(child) {
    const idx = this.children.indexOf(child);
    if (idx >= 0) this.children.splice(idx, 1);
    return child;
  }

  setAttribute(name, value) {
    this.attributes.set(name, String(value));
  }

  getAttribute(name) {
    return this.attributes.get(name) ?? null;
  }

  addEventListener(type, fn) {
    if (!this.listeners.has(type)) this.listeners.set(type, []);
    this.listeners.get(type).push(fn);
  }

  click() {
    for (const fn of this.listeners.get("click") ?? []) {
      fn({ type: "click", target: this });
    }
  }
}

function findAll(root, predicate, out = []) {
  if (!root) return out;
  if (predicate(root)) out.push(root);
  for (const child of root.children ?? []) {
    findAll(child, predicate, out);
  }
  return out;
}

const fakeDoc = {
  createElement(tag) {
    return new FakeElement(tag);
  },
  createComment() {
    return {};
  },
  createTreeWalker() {
    return {
      nextNode() {
        return null;
      },
    };
  },
};

globalThis.HTMLElement = class {};
globalThis.customElements = { define() {}, get() {} };
globalThis.document = fakeDoc;

const __dirname = dirname(fileURLToPath(import.meta.url));
const widgetPath = join(
  __dirname,
  "..",
  "upstream",
  "plugins",
  "claude_questions",
  "widget.js",
);
const cssPath = join(
  __dirname,
  "..",
  "upstream",
  "plugins",
  "claude_questions",
  "widget.css",
);

const widget = await import(widgetPath);

test("widget.js contains zero innerHTML and uses safe DOM APIs", () => {
  const src = readFileSync(widgetPath, "utf8");
  assert.equal(
    /\binnerHTML\b/.test(src),
    false,
    "widget.js must not use innerHTML",
  );
  assert.equal(
    /\bouterHTML\b/.test(src),
    false,
    "widget.js must not use outerHTML",
  );
  assert.equal(
    /\binsertAdjacentHTML\b/.test(src),
    false,
    "widget.js must not use insertAdjacentHTML",
  );
  assert.match(src, /createElement/);
  assert.match(src, /textContent/);
});

test("resolveTrustPath and resolveTrustActionContext block prototype pollution", () => {
  const model = {
    pr: { title: "Safe", checks: [{ status: "ok" }] },
    "a/b": { "c~d": "val" },
  };
  assert.equal(widget.resolveTrustPath("/pr/title", model), "Safe");
  assert.equal(widget.resolveTrustPath("/pr/checks/0/status", model), "ok");
  assert.equal(widget.resolveTrustPath("/a~1b/c~0d", model), "val");
  assert.equal(
    widget.resolveTrustPath("/__proto__/polluted", model),
    undefined,
  );
  assert.equal(widget.resolveTrustPath("/constructor/name", model), undefined);
  assert.equal(widget.resolveTrustPath("/prototype", model), undefined);

  const ctx = widget.resolveTrustActionContext(
    {
      title: { path: "/pr/title" },
      __proto__: { polluted: true },
      constructor: "bad",
      literalVal: { literal: 42 },
    },
    model,
  );
  assert.equal(ctx.title, "Safe");
  assert.equal(ctx.literalVal, 42);
  assert.equal(Object.prototype.hasOwnProperty.call(ctx, "constructor"), false);
  assert.equal({}.polluted, undefined);
});

test("renders all 14 Vitruvian trust catalog components safely and escapes HTML-like text", () => {
  const surface = widget.processTrustSurfaceMessages(
    [
      {
        version: "v0.9",
        createSurface: {
          surfaceId: "trust-1",
          catalogId: widget.VITRUVIAN_TRUST_CATALOG_ID,
        },
      },
      {
        version: "v0.9",
        updateDataModel: {
          surfaceId: "trust-1",
          path: "/",
          value: {
            statusText: "Operational",
            cpu: 0.72,
            branch: "feat/agui",
            xss: "<script>alert(1)</script>",
          },
        },
      },
      {
        version: "v0.9",
        updateComponents: {
          surfaceId: "trust-1",
          components: [
            {
              id: "root",
              component: "VColumn",
              gap: "s3",
              children: [
                "row",
                "card",
                "meter",
                "seg",
                "tag",
                "ban",
                "kv",
                "code",
                "term",
                "acts",
              ],
            },
            {
              id: "row",
              component: "VRow",
              wrap: true,
              children: ["st", "mt"],
            },
            {
              id: "st",
              component: "VStatus",
              signal: "ok",
              text: { path: "/statusText" },
            },
            {
              id: "mt",
              component: "VMetric",
              label: "Host",
              value: "99.9%",
              delta: "-0.1%",
              down: true,
            },
            {
              id: "card",
              component: "VCard",
              kicker: "GATE",
              title: "Release",
              meta: "v1.0",
              live: true,
              child: "txt",
            },
            {
              id: "txt",
              component: "VText",
              variant: "mono",
              text: { path: "/xss" },
            },
            {
              id: "meter",
              component: "VMeter",
              value: { path: "/cpu" },
              tone: "warn",
              label: "CPU",
            },
            { id: "seg", component: "VSegBar", total: 5, filled: 3, warn: 1 },
            { id: "tag", component: "VTag", text: "L1", tone: "accent" },
            {
              id: "ban",
              component: "VBanner",
              tone: "info",
              label: "Policy",
              body: "Verified",
            },
            {
              id: "kv",
              component: "VKeyValue",
              items: [{ key: "Branch", value: { path: "/branch" } }],
            },
            {
              id: "code",
              component: "VCode",
              title: "Cmd",
              code: "bazel test //...",
            },
            {
              id: "term",
              component: "VTerminal",
              title: "Log",
              cursor: true,
              lines: [
                { kind: "cmd", text: "ls" },
                { kind: "ok", text: "PASS" },
                { kind: "warn", text: "WARN" },
                { kind: "err", text: "FAIL" },
              ],
            },
            {
              id: "acts",
              component: "VActionRow",
              actions: [
                {
                  id: "a1",
                  action: "approve",
                  label: "Approve",
                  variant: "primary",
                  confirmTap: true,
                  context: { b: { path: "/branch" } },
                },
                { id: "a2", action: "deny", label: "Deny", variant: "danger" },
              ],
            },
          ],
        },
      },
    ],
    "trust-1",
  );

  const actions = [];
  const cleanups = [];
  let now = 5000;
  const dom = widget.renderTrustSurface(surface, {
    doc: fakeDoc,
    shownAt: 1000,
    nowMs: () => now,
    cleanups,
    onAction: (ev) => actions.push(ev),
  });

  const text = dom.textContent;
  assert.match(text, /Operational/);
  assert.match(text, /99\.9%/);
  assert.match(text, /<script>alert\(1\)<\/script>/);
  assert.match(text, /feat\/agui/);
  assert.match(text, /bazel test/);
  assert.match(text, /PASS/);

  const meters = findAll(dom, (n) => n.getAttribute("role") === "meter");
  assert.equal(meters.length, 1);
  assert.equal(meters[0].getAttribute("aria-valuenow"), "72");

  const segs = findAll(dom, (n) => n.className === "cq-v-segbar");
  assert.equal(segs.length, 1);
  assert.equal(segs[0].children.length, 5);
  assert.equal(segs[0].children[0].className, "on");
  assert.equal(segs[0].children[3].className, "warn");
  assert.equal(segs[0].children[4].className, "");

  // Two-tap arming on Approve: first tap arms only, second tap fires action with resolved context.
  const buttons = findAll(dom, (n) => n.tagName === "BUTTON");
  const approveBtn = buttons.find(
    (b) => b.getAttribute("data-action") === "approve",
  );
  const denyBtn = buttons.find((b) => b.getAttribute("data-action") === "deny");
  assert.ok(approveBtn);
  assert.ok(denyBtn);

  approveBtn.click();
  assert.equal(actions.length, 0, "first tap on approve must only arm");
  assert.match(approveBtn.className, /\bcq-armed\b/);
  assert.equal(approveBtn.getAttribute("aria-pressed"), "true");

  approveBtn.click();
  assert.equal(actions.length, 1, "second tap on approve dispatches action");
  assert.equal(actions[0].surfaceId, "trust-1");
  assert.equal(actions[0].name, "approve");
  assert.deepEqual(actions[0].context, { b: "feat/agui" });

  // Non-sensitive action (deny without confirmTap) fires on first tap.
  denyBtn.click();
  assert.equal(actions.length, 2);
  assert.equal(actions[1].name, "deny");

  // Settle guard ignores taps within SETTLE_MS (800ms) of shownAt.
  now = 1200;
  denyBtn.click();
  assert.equal(actions.length, 2, "tap within SETTLE_MS must be ignored");

  for (const fn of cleanups) fn();
});

test("trust catalog fails closed on unknown components, unknown catalogId, cycles, and missing props", () => {
  const unknownTypeSurface = {
    surfaceId: "s-bad",
    catalogId: widget.VITRUVIAN_TRUST_CATALOG_ID,
    dataModel: {},
    components: [
      { id: "root", component: "VColumn", children: ["evil"] },
      { id: "evil", component: "RawHtml", html: "<img onerror=alert(1)>" },
    ],
  };
  const domUnknown = widget.renderTrustSurface(unknownTypeSurface, {
    doc: fakeDoc,
  });
  assert.match(domUnknown.textContent, /Unsupported A2UI component type/);
  assert.equal(findAll(domUnknown, (n) => n.tagName === "IMG").length, 0);

  const badCatalogDom = widget.renderTrustSurface(
    {
      surfaceId: "s-cat",
      catalogId: "https://untrusted.example/catalog.json",
      components: [{ id: "root", component: "VText", text: "nope" }],
    },
    { doc: fakeDoc },
  );
  assert.match(badCatalogDom.textContent, /Unsupported A2UI catalog/);

  const missingPropDom = widget.renderTrustSurface(
    {
      surfaceId: "s-prop",
      catalogId: widget.VITRUVIAN_TRUST_CATALOG_ID,
      components: [{ id: "root", component: "VStatus", signal: "ok" }],
    },
    { doc: fakeDoc },
  );
  assert.match(missingPropDom.textContent, /missing required prop "text"/);

  const cycleDom = widget.renderTrustSurface(
    {
      surfaceId: "s-cyc",
      catalogId: widget.VITRUVIAN_TRUST_CATALOG_ID,
      components: [{ id: "root", component: "VColumn", children: ["root"] }],
    },
    { doc: fakeDoc },
  );
  assert.match(cycleDom.textContent, /Cyclic A2UI reference/);

  const css = readFileSync(cssPath, "utf8");
  for (const cls of [
    ".cq-v-status",
    ".cq-v-metric",
    ".cq-v-meter",
    ".cq-v-segbar",
    ".cq-v-tag",
    ".cq-v-banner",
    ".cq-v-kv",
    ".cq-v-code",
    ".cq-v-term",
    ".cq-v-action-row",
  ]) {
    assert.ok(css.includes(cls), `widget.css must define ${cls}`);
  }
});
