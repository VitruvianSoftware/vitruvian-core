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

// Builds Userkit's popup and dashboard: one tab per tenant, each showing the
// tenant's own popup or dashboard page in a frame. Frames load on first open.
"use strict";

(function () {
  const HOST = "__userkit";
  const view =
    new URLSearchParams(location.search).get("view") === "dashboard"
      ? "dashboard"
      : "popup";
  const { tenants } = globalThis.__userkit.config;
  const nav = document.querySelector("nav");
  const main = document.querySelector("main");
  const STORE = `userkit:last-tab:${view}`;
  document.body.classList.add(view);

  const tabs = tenants
    .filter((t) => t.views[view])
    .map((t) => {
      const button = document.createElement("button");
      button.role = "tab";
      button.textContent = t.tab;
      button.dataset.tenant = t.id;
      nav.appendChild(button);
      return { tenant: t, button, frame: null };
    });

  function select(tab) {
    for (const t of tabs) {
      const on = t === tab;
      t.button.setAttribute("aria-selected", String(on));
      if (on && !t.frame) {
        t.frame = document.createElement("iframe");
        t.frame.src =
          t.tenant.views[view] + (view === "popup" ? "" : location.hash);
        t.frame.title = t.tenant.tab;
        main.appendChild(t.frame);
      }
      if (t.frame) t.frame.hidden = !on;
    }
    try {
      localStorage.setItem(STORE, tab.tenant.id);
    } catch {
      /* storage may be unavailable */
    }
  }

  nav.addEventListener("click", (e) => {
    const tab = tabs.find((t) => t.button === e.target);
    if (tab) select(tab);
  });

  addEventListener("message", (e) => {
    if (e.origin === location.origin && e.data && e.data[HOST] === "close")
      window.close();
  });

  let last = null;
  try {
    last = localStorage.getItem(STORE);
  } catch {
    /* storage may be unavailable */
  }
  const wanted = new URLSearchParams(location.search).get("tenant") || last;
  select(tabs.find((t) => t.tenant.id === wanted) || tabs[0]);
})();
