// ==UserScript==
// @name         Dark mode anywhere
// @namespace    https://vitruviansoftware.dev/userkit/catalog
// @version      1.0.0
// @description  Press Alt+Shift+D to give a site without a dark mode a dark one. Photos and videos keep their real colours. Each site remembers your choice, with no flash of white.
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

  const key = `dark:${location.hostname}`;
  // Inverting the page turns white to black; turning the hue half way round
  // keeps reds red and blues blue. Media are turned back, so they look real.
  // A slight contrast cut makes the black a soft near-black.
  const CSS = `
    html { filter: invert(1) hue-rotate(180deg) contrast(0.9) !important; background: #fff !important; }
    img, picture, video, canvas, iframe, embed, object, svg image, [style*="background-image"] {
      filter: invert(1) hue-rotate(180deg) !important;
    }
    picture img, picture video { filter: none !important; }
  `;
  const style = document.createElement("style");
  style.dataset.userkitDarkMode = "";
  style.textContent = CSS;

  function apply(on) {
    if (on) {
      if (!style.isConnected)
        (document.head || document.documentElement).append(style);
    } else {
      style.remove();
    }
  }
  // At document-start there may be no <html> yet; add the style the moment there is.
  const start = GM_getValue(key, false);
  if (start) {
    if (document.documentElement) apply(true);
    else
      new MutationObserver(
        (_, o) => document.documentElement && (o.disconnect(), apply(true)),
      ).observe(document, { childList: true });
  }

  function toggle() {
    const on = !style.isConnected;
    GM_setValue(key, on);
    apply(on);
  }

  window.addEventListener(
    "keydown",
    (e) => {
      if (
        e.altKey &&
        e.shiftKey &&
        !e.ctrlKey &&
        !e.metaKey &&
        e.code === "KeyD"
      ) {
        e.preventDefault();
        e.stopImmediatePropagation();
        toggle();
      }
    },
    true,
  );
  GM_registerMenuCommand("Dark mode on this site (Alt+Shift+D)", toggle);
})();
