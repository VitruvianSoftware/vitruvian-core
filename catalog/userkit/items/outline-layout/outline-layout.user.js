// ==UserScript==
// @name         Outline the layout
// @namespace    https://vitruviansoftware.dev/userkit/catalog
// @version      1.0.0
// @description  Alt+Shift+O outlines every element on the page, coloured by how deeply it is nested, to see how a layout is built and find what overflows. Press again to hide.
// @author       Vitruvian Software
// @license      MIT
// @match        *://*/*
// @grant        GM_registerMenuCommand
// ==/UserScript==

(() => {
  "use strict";

  // One colour per nesting level, cycling after ten: "* * *" matches
  // everything at least three levels deep, so each rule overrides the last.
  const HUES = [0, 30, 55, 120, 170, 200, 230, 270, 300, 330];
  const css = HUES.map(
    (hue, depth) =>
      `${Array(depth + 1)
        .fill("*")
        .join(
          " ",
        )} { outline: 1px solid hsl(${hue} 85% 50% / .75) !important; outline-offset: -1px !important; }`,
  ).join("\n");
  const style = document.createElement("style");
  style.dataset.userkitOutline = "";
  style.textContent = css;

  const toggle = () =>
    style.isConnected ? style.remove() : document.documentElement.append(style);
  document.addEventListener("keydown", (e) => {
    if (
      e.altKey &&
      e.shiftKey &&
      !e.ctrlKey &&
      !e.metaKey &&
      e.code === "KeyO"
    ) {
      e.preventDefault();
      toggle();
    }
  });
  GM_registerMenuCommand("Outline the layout (Alt+Shift+O)", toggle);
})();
