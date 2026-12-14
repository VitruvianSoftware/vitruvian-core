// ==UserScript==
// @name         Let me copy and paste
// @namespace    https://vitruviansoftware.dev/userkit/catalog
// @version      1.0.0
// @description  On sites that block copy, paste, text selection or the right-click menu, press Alt+Shift+V to turn the blocking off for that site. Press it again to undo.
// @author       Vitruvian Software
// @license      MIT
// @match        *://*/*
// @grant        GM_getValue
// @grant        GM_setValue
// @grant        GM_registerMenuCommand
// @run-at       document-start
// ==/UserScript==

(() => {
  "use strict";

  // Off by default: rich editors (documents, spreadsheets, chat) handle paste
  // themselves, and stopping their handlers would break them.
  const key = `on:${location.hostname}`;
  let on = GM_getValue(key, false);

  const EVENTS = [
    "copy",
    "cut",
    "paste",
    "contextmenu",
    "selectstart",
    "dragstart",
  ];
  // Runs first (window, capture, added at document-start), so the page's own
  // handlers never see the event and cannot cancel what the browser does.
  const shield = (e) => {
    if (!on) return;
    if (e.type === "keydown") {
      const mod = e.ctrlKey || e.metaKey;
      if (!mod || !["KeyA", "KeyC", "KeyV", "KeyX"].includes(e.code)) return;
    }
    e.stopImmediatePropagation();
  };
  for (const type of [...EVENTS, "keydown"])
    window.addEventListener(type, shield, true);

  let style;
  function apply() {
    if (on && !style) {
      style = document.createElement("style");
      style.textContent =
        "*, *::before, *::after { user-select: text !important; -webkit-user-select: text !important; }";
      (document.head || document.documentElement).append(style);
    } else if (!on && style) {
      style.remove();
      style = null;
    }
  }
  if (document.documentElement) apply();
  else document.addEventListener("DOMContentLoaded", apply, { once: true });

  function notice(text) {
    const n = document.createElement("div");
    n.popover = "manual";
    n.textContent = text;
    n.style.cssText =
      "all:initial;position:fixed;inset:auto 0 24px;margin:0 auto;width:max-content;max-width:90vw;" +
      "font:500 13px/1.3 system-ui,sans-serif;color:#fff;background:rgba(17,24,39,.9);padding:8px 14px;border-radius:8px";
    document.documentElement.append(n);
    n.showPopover();
    setTimeout(() => n.remove(), 1800);
  }

  function toggle() {
    on = !on;
    GM_setValue(key, on);
    apply();
    notice(
      on
        ? `Copy and paste allowed on ${location.hostname}`
        : `${location.hostname} is back to its own rules`,
    );
  }

  window.addEventListener(
    "keydown",
    (e) => {
      if (
        e.altKey &&
        e.shiftKey &&
        !e.ctrlKey &&
        !e.metaKey &&
        e.code === "KeyV"
      ) {
        e.preventDefault();
        e.stopImmediatePropagation();
        toggle();
      }
    },
    true,
  );
  GM_registerMenuCommand(
    "Allow copy and paste on this site (Alt+Shift+V)",
    toggle,
  );
})();
