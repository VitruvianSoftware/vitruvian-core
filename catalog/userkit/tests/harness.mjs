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

// Turns a catalog item into what a browser test injects: a user script wrapped
// as Violentmonkey would run it (with GM_* stand-ins backed by localStorage),
// or a user style's CSS with its options at their defaults, as Stylus applies
// it. The stand-ins record what the item did, under window.__gm, so a test can
// check it (the clipboard text, the menu commands).
import { kindOf, parseHeader } from "../tools/catalog.mjs";

// ── Scripts ─────────────────────────────────────────────────────────────────

const GM_SHIM = `(() => {
  if (window.__gm) return;
  const KEY = "__gm:";
  const gm = (window.__gm = { clipboard: null, menu: {}, styles: [] });
  const get = (k, d) => {
    const v = localStorage.getItem(KEY + k);
    return v === null ? d : JSON.parse(v);
  };
  const set = (k, v) => localStorage.setItem(KEY + k, JSON.stringify(v));
  const del = (k) => localStorage.removeItem(KEY + k);
  const list = () => Object.keys(localStorage).filter((k) => k.startsWith(KEY)).map((k) => k.slice(KEY.length));
  const addStyle = (css) => {
    const s = document.createElement("style");
    s.textContent = css;
    (document.head || document.documentElement).append(s);
    gm.styles.push(css);
    return s;
  };
  Object.assign(window, {
    GM_getValue: get,
    GM_setValue: set,
    GM_deleteValue: del,
    GM_listValues: list,
    GM_addStyle: addStyle,
    GM_setClipboard: (text) => { gm.clipboard = String(text); },
    GM_registerMenuCommand: (name, fn) => { gm.menu[name] = fn; return name; },
    GM_unregisterMenuCommand: (name) => { delete gm.menu[name]; },
    GM: {
      getValue: async (k, d) => get(k, d),
      setValue: async (k, v) => set(k, v),
      deleteValue: async (k) => del(k),
      listValues: async () => list(),
      setClipboard: async (t) => { gm.clipboard = String(t); },
    },
  });
})();`;

/** The init script that runs `code` (a user script) as Violentmonkey would, at its @run-at. */
export function scriptInit(code, header) {
  const runAt = header.find(([k]) => k === "run-at")?.[1] || "document-end";
  const name = header.find(([k]) => k === "name")?.[1] || "";
  const version = header.find(([k]) => k === "version")?.[1] || "";
  const info = JSON.stringify({
    script: { name, version },
    scriptHandler: "Violentmonkey (test)",
  });
  return `${GM_SHIM}
(() => {
  const GM_info = ${info};
  const run = () => {
    try {
      (function () {
${code}
      })();
    } catch (err) {
      setTimeout(() => { throw err; });
    }
  };
  const at = ${JSON.stringify(runAt)};
  if (at === "document-start") run();
  else if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", run, { once: true });
  else run();
})();`;
}

// ── Styles ──────────────────────────────────────────────────────────────────

/** The default of one @var line, as the default preprocessor substitutes it. */
export function varDefault(spec) {
  const m = spec.match(
    /^(\w+)\s+([\w-]+)\s+(["'])(?:\\.|(?!\3).)*\3\s*([\s\S]*)$/,
  );
  if (!m) throw new Error(`cannot read @var ${spec}`);
  const [, type, name, , rest] = m;
  let value = rest.trim();
  if (type === "select") {
    const options = JSON.parse(value);
    if (Array.isArray(options)) {
      const pick = options.find((o) => o.endsWith("*")) ?? options[0];
      value = pick.replace(/\*$/, "").replace(/^[^:]*:/, "");
    } else {
      const keys = Object.keys(options);
      const key = keys.find((k) => k.endsWith("*")) ?? keys[0];
      value = options[key];
    }
  } else if (type === "text" && /^["']/.test(value)) {
    value = value.slice(1, -1);
  } else if (type === "number" || type === "range") {
    const arr = JSON.parse(value);
    value = `${arr[0]}${typeof arr.at(-1) === "string" ? arr.at(-1) : ""}`;
  }
  return [name, value];
}

/** Removes `@-moz-document …{` and its closing brace, keeping the rules inside. */
export function unwrapDocumentRules(css) {
  let out = "";
  let i = 0;
  for (;;) {
    const at = css.indexOf("@-moz-document", i);
    if (at < 0) return out + css.slice(i);
    const open = css.indexOf("{", at);
    out += css.slice(i, at);
    let depth = 1;
    let j = open + 1;
    for (; j < css.length && depth; j++) {
      if (css[j] === "{") depth++;
      else if (css[j] === "}") depth--;
    }
    out += css.slice(open + 1, j - 1);
    i = j;
  }
}

/**
 * A user style's CSS as Stylus applies it on a matching page, options at their
 * defaults. With the default preprocessor Stylus puts each @var on :root as a
 * custom property (--name), which the style reads with var(--name).
 */
export function styleCss(code, header) {
  const vars = header
    .filter(([k]) => k === "var")
    .map(([, v]) => varDefault(v));
  const body = code.replace(
    /\/\*[ \t]*==UserStyle==[\s\S]*?==\/UserStyle==[ \t]*\*\//,
    "",
  );
  const root = vars.length
    ? `:root {\n${vars.map(([n, v]) => `  --${n}: ${v};\n`).join("")}}\n`
    : "";
  return root + unwrapDocumentRules(body);
}

/** The init script that adds `css` to every document as early as it can. */
export function styleInit(css) {
  return `(() => {
  const css = ${JSON.stringify(css)};
  const add = () => {
    const s = document.createElement("style");
    s.id = "__userkit_test_style";
    s.textContent = css;
    document.documentElement.append(s);
  };
  if (document.documentElement) add();
  else new MutationObserver((_, o) => document.documentElement && (o.disconnect(), add())).observe(document, { childList: true });
})();`;
}

/** The init script for an item's code file, whichever kind it is. */
export function itemInit(file, code) {
  const kind = kindOf(file);
  const header = parseHeader(code, kind);
  return kind === "script"
    ? scriptInit(code, header)
    : styleInit(styleCss(code, header));
}
