// ==UserScript==
// @name         JSON viewer
// @namespace    https://vitruviansoftware.dev/userkit/catalog
// @version      1.0.0
// @description  Turns raw JSON responses into a tree you can fold, with clickable links, a raw view, and one click to copy the path to any value.
// @author       Vitruvian Software
// @license      MIT
// @match        *://*/*
// @match        file:///*
// @grant        GM_addStyle
// @grant        GM_setClipboard
// ==/UserScript==

(() => {
  "use strict";

  const MAX_BYTES = 5 * 1024 * 1024;
  const OPEN_EVERYTHING_BELOW = 1500; // nodes; bigger documents open two levels

  // ── Is this page a JSON document? ──────────────────────────────────────────
  const type = document.contentType || "";
  const jsonType = /^application\/([\w.+-]+\+)?json$|^text\/json$/.test(type);
  if (!jsonType && type !== "text/plain") return;
  const body = document.body;
  if (!body) return;
  // Chrome shows JSON as one <pre> (and, lately, its own pretty-print bar).
  const pre = body.querySelector("pre");
  const text = (pre ? pre.textContent : body.textContent) || "";
  if (text.length > MAX_BYTES || !/^\s*[[{]/.test(text)) return;
  let data;
  try {
    data = JSON.parse(text);
  } catch {
    return; // not JSON after all: leave the page as it is
  }

  // ── Paths ──────────────────────────────────────────────────────────────────
  const IDENT = /^[A-Za-z_$][\w$]*$/;
  const childPath = (parent, key) =>
    typeof key === "number"
      ? `${parent}[${key}]`
      : IDENT.test(key)
        ? `${parent}.${key}`
        : `${parent}[${JSON.stringify(key)}]`;

  // ── Rendering ──────────────────────────────────────────────────────────────
  let count = 0;
  (function countNodes(v) {
    count++;
    if (v && typeof v === "object") for (const k in v) countNodes(v[k]);
  })(data);
  const openDepth = count < OPEN_EVERYTHING_BELOW ? Infinity : 2;

  const el = (tag, cls, txt) => {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (txt !== undefined) e.textContent = txt;
    return e;
  };

  function keyLabel(key, path) {
    const k = el(
      "span",
      "jv-key",
      typeof key === "number" ? String(key) : JSON.stringify(key),
    );
    k.dataset.path = path;
    k.title = `Copy ${path}`;
    return k;
  }

  function scalar(v) {
    if (v === null) return el("span", "jv-null", "null");
    if (typeof v === "string") {
      if (/^https?:\/\/\S+$/.test(v)) {
        const a = el("a", "jv-str", JSON.stringify(v));
        a.href = v;
        a.rel = "noreferrer noopener";
        return a;
      }
      return el("span", "jv-str", JSON.stringify(v));
    }
    return el("span", typeof v === "number" ? "jv-num" : "jv-bool", String(v));
  }

  function node(key, value, path, depth) {
    const row = el("div", "jv-row");
    const isObj = value && typeof value === "object";
    if (!isObj) {
      if (key !== null)
        row.append(keyLabel(key, path), el("span", "jv-punct", ": "));
      row.append(scalar(value));
      return row;
    }
    const array = Array.isArray(value);
    const keys = array ? value.map((_, i) => i) : Object.keys(value);
    const details = el("details", "jv-node");
    const summary = el("summary");
    if (key !== null)
      summary.append(keyLabel(key, path), el("span", "jv-punct", ": "));
    summary.append(el("span", "jv-punct", array ? "[" : "{"));
    summary.append(
      el(
        "span",
        "jv-count",
        ` ${keys.length} ${array ? (keys.length === 1 ? "item" : "items") : keys.length === 1 ? "key" : "keys"} `,
      ),
    );
    details.append(summary);
    let filled = false;
    const fill = () => {
      if (filled) return;
      filled = true;
      const kids = el("div", "jv-kids");
      for (const k of keys)
        kids.append(node(k, value[k], childPath(path, k), depth + 1));
      details.insertBefore(kids, close);
    };
    const close = el("div", "jv-punct jv-close", array ? "]" : "}");
    details.append(close);
    details.addEventListener("toggle", () => details.open && fill());
    if (depth < openDepth) {
      details.open = true;
      fill();
    }
    row.append(details);
    return row;
  }

  // ── The page ───────────────────────────────────────────────────────────────
  GM_addStyle(`
    :root { color-scheme: light dark; --bg:#fbfbfa; --fg:#1f2328; --muted:#6e7781; --key:#0b5cad; --str:#1a7f37;
      --num:#9a3412; --kw:#8250df; --bar:#f0f1f3; --line:#d8dee4; }
    @media (prefers-color-scheme: dark) { :root { --bg:#16181d; --fg:#e6e8eb; --muted:#8b949e; --key:#79b8ff;
      --str:#85e89d; --num:#ffab70; --kw:#d2a8ff; --bar:#1f232a; --line:#30363d; } }
    html, body { margin:0; background:var(--bg); color:var(--fg); }
    body { font:13px/1.55 ui-monospace,SFMono-Regular,Menlo,Consolas,monospace; }
    .jv-bar { position:sticky; top:0; display:flex; gap:6px; align-items:center; padding:8px 12px;
      background:var(--bar); border-bottom:1px solid var(--line); font-family:system-ui,sans-serif; z-index:1; }
    .jv-bar button { font:inherit; font-size:12px; padding:3px 10px; border:1px solid var(--line); border-radius:6px;
      background:var(--bg); color:var(--fg); cursor:pointer; }
    .jv-bar button[aria-pressed=true] { background:var(--fg); color:var(--bg); }
    .jv-bar .jv-info { margin-left:auto; color:var(--muted); font-size:12px; }
    .jv-tree { padding:10px 16px 40px; }
    .jv-kids { padding-left:18px; border-left:1px dotted var(--line); margin-left:3px; }
    details > summary { cursor:pointer; list-style:none; }
    details > summary::-webkit-details-marker { display:none; }
    details > summary::before { content:"▸"; display:inline-block; width:14px; margin-left:-14px; color:var(--muted); }
    details[open] > summary::before { content:"▾"; }
    details:not([open]) > .jv-close { display:none; }
    details[open] > summary .jv-count { display:none; }
    .jv-row { padding-left:14px; }
    .jv-key { color:var(--key); cursor:copy; }
    .jv-key:hover { text-decoration:underline; }
    .jv-str { color:var(--str); word-break:break-word; }
    a.jv-str { text-decoration:underline; }
    .jv-num { color:var(--num); } .jv-bool, .jv-null { color:var(--kw); }
    .jv-punct, .jv-count { color:var(--muted); }
    .jv-raw { margin:0; padding:10px 16px; white-space:pre-wrap; word-break:break-word; font:inherit; }
    .jv-toast { position:fixed; bottom:16px; left:50%; transform:translateX(-50%); padding:6px 12px; border-radius:6px;
      background:var(--fg); color:var(--bg); font:12px system-ui,sans-serif; opacity:0; transition:opacity .15s; }
    .jv-toast.on { opacity:1; }
  `);

  const bar = el("div", "jv-bar");
  const treeBtn = el("button", "", "Tree");
  const rawBtn = el("button", "", "Raw");
  const expandBtn = el("button", "", "Expand all");
  const collapseBtn = el("button", "", "Collapse all");
  const info = el(
    "span",
    "jv-info",
    `${count.toLocaleString()} values · click a key to copy its path`,
  );
  for (const b of [treeBtn, rawBtn, expandBtn, collapseBtn]) b.type = "button";
  bar.append(treeBtn, rawBtn, expandBtn, collapseBtn, info);
  const tree = el("div", "jv-tree");
  tree.append(node(null, data, "$", 0));
  const raw = el("pre", "jv-raw", JSON.stringify(data, null, 2));
  const toast = el("div", "jv-toast");

  body.replaceChildren(bar, tree, raw, toast);
  document.documentElement.dataset.userkitJsonViewer = "on";

  const mode = (m) => {
    tree.hidden = m !== "tree";
    raw.hidden = m !== "raw";
    expandBtn.disabled = collapseBtn.disabled = m !== "tree";
    treeBtn.setAttribute("aria-pressed", String(m === "tree"));
    rawBtn.setAttribute("aria-pressed", String(m === "raw"));
  };
  mode("tree");
  treeBtn.onclick = () => mode("tree");
  rawBtn.onclick = () => mode("raw");
  expandBtn.onclick = () => {
    // Opening fills each node's children, which may hold more closed nodes.
    for (
      let closed;
      (closed = tree.querySelectorAll("details:not([open])")).length;
    ) {
      for (const d of closed) {
        d.open = true;
        d.dispatchEvent(new Event("toggle"));
      }
    }
  };
  collapseBtn.onclick = () => {
    for (const d of tree.querySelectorAll("details")) d.open = false;
    tree.querySelector("details").open = true;
  };

  let toastTimer;
  tree.addEventListener("click", (e) => {
    const key = e.target.closest(".jv-key");
    if (!key) return;
    e.preventDefault(); // a key inside <summary> would otherwise fold the node
    GM_setClipboard(key.dataset.path);
    toast.textContent = `Copied ${key.dataset.path}`;
    toast.classList.add("on");
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => toast.classList.remove("on"), 1400);
  });
})();
