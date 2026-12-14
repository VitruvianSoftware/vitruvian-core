// ==UserScript==
// @name         Reading progress bar
// @namespace    https://vitruviansoftware.dev/userkit/catalog
// @version      1.0.0
// @description  A thin bar along the top of long pages shows how far through you are. It stays out of the way: no clicks, no layout shift, and it only appears where a page is long.
// @author       Vitruvian Software
// @license      MIT
// @match        *://*/*
// @grant        none
// @noframes
// ==/UserScript==

(() => {
  "use strict";

  const LONG = 1.5; // pages shorter than 1.5 screens get no bar
  const bar = document.createElement("div");
  bar.setAttribute("aria-hidden", "true");
  bar.dataset.userkitProgress = "";
  bar.style.cssText =
    "all:initial;position:fixed;top:0;left:0;height:3px;width:100%;z-index:2147483646;pointer-events:none;" +
    "transform-origin:0 50%;transform:scaleX(0);background:linear-gradient(90deg,#5980a6,#7fb0d9);" +
    "box-shadow:0 0 6px rgba(89,128,166,.5);transition:transform .08s linear,opacity .2s;opacity:0";
  document.documentElement.append(bar);

  let frame = 0;
  function update() {
    frame = 0;
    const scroller = document.scrollingElement || document.documentElement;
    const range = scroller.scrollHeight - scroller.clientHeight;
    const long = scroller.scrollHeight > scroller.clientHeight * LONG;
    const done =
      range > 0 ? Math.min(1, Math.max(0, scroller.scrollTop / range)) : 0;
    bar.style.opacity = long && !document.fullscreenElement ? "1" : "0";
    bar.style.transform = `scaleX(${done})`;
    bar.dataset.progress = long ? done.toFixed(2) : "";
  }
  const schedule = () => frame || (frame = requestAnimationFrame(update));
  addEventListener("scroll", schedule, { passive: true });
  addEventListener("resize", schedule, { passive: true });
  document.addEventListener("fullscreenchange", schedule);
  new ResizeObserver(schedule).observe(document.documentElement);
  update();
})();
