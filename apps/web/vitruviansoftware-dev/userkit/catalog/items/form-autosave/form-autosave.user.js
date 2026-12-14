// ==UserScript==
// @name         Never lose what you typed
// @namespace    https://vitruviansoftware.dev/userkit/catalog
// @version      1.0.0
// @description  Keeps a copy of long text you type into text boxes, on your computer only. If the page reloads or closes before you send it, a Restore button brings it back.
// @author       Vitruvian Software
// @license      MIT
// @match        *://*/*
// @grant        GM_getValue
// @grant        GM_setValue
// @grant        GM_deleteValue
// @grant        GM_listValues
// ==/UserScript==

(() => {
  "use strict";

  const MIN_LENGTH = 20; // shorter text is not worth a prompt
  const KEEP_DAYS = 7;
  const MAX_DRAFTS = 100;
  const PREFIX = "draft:";

  // ── Storage: one draft per text box, kept a week ───────────────────────────
  (function prune() {
    const now = Date.now();
    const drafts = GM_listValues()
      .filter((k) => k.startsWith(PREFIX))
      .map((k) => [k, GM_getValue(k, null)])
      .filter(([k, d]) => {
        const fresh = d && now - d.at < KEEP_DAYS * 864e5;
        if (!fresh) GM_deleteValue(k);
        return fresh;
      })
      .sort((a, b) => b[1].at - a[1].at);
    for (const [k] of drafts.slice(MAX_DRAFTS)) GM_deleteValue(k);
  })();

  /** A key for the text box that stays the same when the page is reloaded. */
  function keyOf(box) {
    const all = [...document.querySelectorAll("textarea")];
    const id = box.name || box.id || `#${all.indexOf(box)}`;
    return `${PREFIX}${location.origin}${location.pathname}${location.search}|${id}`;
  }

  const timers = new WeakMap();
  function save(box) {
    clearTimeout(timers.get(box));
    timers.set(
      box,
      setTimeout(() => {
        const text = box.value;
        if (text.trim().length >= MIN_LENGTH)
          GM_setValue(keyOf(box), { text, at: Date.now() });
        else if (!text.trim()) GM_deleteValue(keyOf(box));
      }, 400),
    );
  }
  const forget = (box) => {
    clearTimeout(timers.get(box));
    GM_deleteValue(keyOf(box));
  };

  // ── Restoring ──────────────────────────────────────────────────────────────
  function ago(ms) {
    const m = Math.round(ms / 6e4);
    if (m < 1) return "just now";
    if (m < 60) return `${m} min ago`;
    const h = Math.round(m / 60);
    return h < 24 ? `${h} h ago` : `${Math.round(h / 24)} d ago`;
  }

  function setValue(box, text) {
    // The prototype's setter, then an input event, so page frameworks see it.
    Object.getOwnPropertyDescriptor(
      HTMLTextAreaElement.prototype,
      "value",
    ).set.call(box, text);
    box.dispatchEvent(new Event("input", { bubbles: true }));
  }

  function offer(box) {
    if (
      box.dataset.userkitDraft ||
      box.value.trim() ||
      box.disabled ||
      box.readOnly
    )
      return;
    box.dataset.userkitDraft = "seen";
    const draft = GM_getValue(keyOf(box), null);
    if (!draft || !draft.text) return;
    const chip = document.createElement("div");
    chip.style.cssText = "all:initial;display:block;margin:4px 0";
    const root = chip.attachShadow({ mode: "open" });
    root.innerHTML = `<style>
      div { display:inline-flex; gap:8px; align-items:center; font:13px/1.2 system-ui,sans-serif; color:#1f2328;
        background:#fff8c5; border:1px solid #d4a72c; border-radius:8px; padding:6px 8px 6px 10px; }
      button { font:inherit; cursor:pointer; border-radius:6px; padding:3px 9px; border:1px solid #1f2328; background:#1f2328; color:#fff; }
      button.x { background:transparent; color:#1f2328; border-color:transparent; padding:3px 6px; }
      @media (prefers-color-scheme: dark) { div { color:#f0e7c1; background:#3b2e00; border-color:#9e7a12; }
        button { background:#f0e7c1; color:#1f1600; border-color:#f0e7c1; } button.x { color:#f0e7c1; } }
    </style><div role="status"><span></span><button type="button" class="restore">Restore</button><button type="button" class="x" aria-label="Dismiss">✕</button></div>`;
    const words = draft.text.trim().split(/\s+/).length;
    root.querySelector("span").textContent =
      `You typed ${words} word${words === 1 ? "" : "s"} here ${ago(Date.now() - draft.at)}.`;
    root.querySelector(".restore").onclick = () => {
      setValue(box, draft.text);
      box.focus();
      chip.remove();
    };
    root.querySelector(".x").onclick = () => {
      forget(box);
      chip.remove();
    };
    box.after(chip);
  }

  // ── Wiring ─────────────────────────────────────────────────────────────────
  document.addEventListener(
    "input",
    (e) => {
      if (e.target instanceof HTMLTextAreaElement && e.isTrusted)
        save(e.target);
    },
    true,
  );

  // Sent: a submitted form, or a chat box the page empties after Enter.
  document.addEventListener(
    "submit",
    (e) => {
      for (const box of e.target.querySelectorAll("textarea")) forget(box);
    },
    true,
  );
  document.addEventListener(
    "keydown",
    (e) => {
      const box = e.target;
      if (
        !(box instanceof HTMLTextAreaElement) ||
        e.key !== "Enter" ||
        e.shiftKey
      )
        return;
      setTimeout(() => !box.value.trim() && forget(box), 300);
    },
    true,
  );

  const scan = () => document.querySelectorAll("textarea").forEach(offer);
  scan();
  let scheduled = false;
  new MutationObserver(() => {
    if (scheduled) return;
    scheduled = true;
    setTimeout(() => {
      scheduled = false;
      scan();
    }, 250);
  }).observe(document.documentElement, { childList: true, subtree: true });
})();
