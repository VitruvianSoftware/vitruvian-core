// ==UserScript==
// @name         Copy buttons on code blocks
// @namespace    https://vitruviansoftware.dev/userkit/catalog
// @version      1.0.0
// @description  Adds a Copy button to every code block on every site, including ones that appear as you scroll. Skips blocks that already have one.
// @author       Vitruvian Software
// @license      MIT
// @match        *://*/*
// @grant        GM_setClipboard
// ==/UserScript==

(() => {
  "use strict";

  const DONE = "userkitCopy";
  // Blocks whose site already offers a copy button nearby.
  const HAS_OWN =
    'clipboard-copy, [aria-label*="copy" i], [title*="copy" i], [data-clipboard-text], [class*="copy-button" i], [class*="copybutton" i]';

  /** Whether the block, or a wrapper around it and nothing else, has a copy control. */
  function hasOwnButton(pre) {
    if (pre.querySelector(HAS_OWN)) return true;
    if (
      [pre.previousElementSibling, pre.nextElementSibling].some((s) =>
        s?.matches(HAS_OWN),
      )
    )
      return true;
    // Up to three wrappers (div.highlight > div.snippet > pre), stopping at
    // one that holds more than this block.
    let wrap = pre.parentElement;
    for (
      let i = 0;
      i < 3 && wrap && wrap !== document.body;
      i++, wrap = wrap.parentElement
    ) {
      if (wrap.querySelectorAll("pre").length > 1) break;
      if (wrap.querySelector(HAS_OWN)) return true;
    }
    return false;
  }

  function decorate(pre) {
    if (pre.dataset[DONE] || pre.closest("[contenteditable], textarea")) return;
    pre.dataset[DONE] = "1";
    const text = () => pre.innerText.replace(/\n$/, "");
    if (!text().trim() || hasOwnButton(pre)) return;

    const host = document.createElement("span");
    host.style.cssText =
      "all:initial;position:absolute;top:6px;right:6px;z-index:2147483646;opacity:0;transition:opacity .12s";
    const root = host.attachShadow({ mode: "open" });
    root.innerHTML = `<style>
      button { font: 500 12px/1 system-ui, sans-serif; padding: 5px 9px; border-radius: 6px; cursor: pointer;
        color: #1f2328; background: rgba(246,248,250,.92); border: 1px solid rgba(31,35,40,.18); }
      button:hover { background: #fff; }
      button.done { color: #fff; background: #1a7f37; border-color: #1a7f37; }
      @media (prefers-color-scheme: dark) { button { color: #e6e8eb; background: rgba(33,38,45,.92); border-color: rgba(240,246,252,.2); } }
    </style><button type="button" part="button">Copy</button>`;
    const button = root.querySelector("button");
    button.addEventListener("click", (e) => {
      e.preventDefault();
      e.stopPropagation();
      GM_setClipboard(text());
      button.textContent = "Copied";
      button.classList.add("done");
      setTimeout(() => {
        button.textContent = "Copy";
        button.classList.remove("done");
      }, 1200);
    });

    // Anchor the button to the block without moving the block's own layout.
    if (getComputedStyle(pre).position === "static")
      pre.style.position = "relative";
    pre.append(host);
    const show = (on) => (host.style.opacity = on ? "1" : "0");
    pre.addEventListener("mouseenter", () => show(true));
    pre.addEventListener("mouseleave", () => show(false));
    button.addEventListener("focus", () => show(true));
    button.addEventListener("blur", () => show(false));
  }

  const scan = (root) => {
    if (root.nodeType !== 1) return;
    if (root.matches("pre")) decorate(root);
    for (const pre of root.querySelectorAll("pre")) decorate(pre);
  };
  scan(document.documentElement);

  // Pages that load content later (docs sites, chat apps, single-page apps).
  let queued = [];
  let scheduled = false;
  new MutationObserver((records) => {
    for (const r of records) queued.push(...r.addedNodes);
    if (scheduled) return;
    scheduled = true;
    requestAnimationFrame(() => {
      const nodes = queued;
      queued = [];
      scheduled = false;
      nodes.forEach(scan);
    });
  }).observe(document.documentElement, { childList: true, subtree: true });
})();
