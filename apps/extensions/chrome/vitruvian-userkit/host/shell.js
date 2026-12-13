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
// tenant's own popup or dashboard page in a frame, and a Catalog tab
// (catalog.html). Frames load on first open.
// The header's theme control (theme.js) also sets each tenant's own theme
// setting, through the message tenants.json names for it, so the tenant's
// pages match Userkit's.
"use strict";

(function () {
  const HOST = "__userkit";
  const view =
    new URLSearchParams(location.search).get("view") === "dashboard"
      ? "dashboard"
      : "popup";
  const { config, theme } = globalThis.__userkit;
  const { tenants } = config;
  const nav = document.querySelector("nav");
  const main = document.querySelector("main");
  const STORE = `userkit:last-tab:${view}`;
  document.body.classList.add(view);

  // The tenants' own pages, then Userkit's Catalog tab (catalog.html), which
  // is shown the same way: a page in a frame, loaded on first open.
  const pages = [
    ...tenants,
    ...(config.catalog
      ? [
          {
            id: "catalog",
            label: "Catalog",
            tab: "Catalog",
            views: {
              popup: "/userkit/catalog.html?view=popup",
              dashboard: "/userkit/catalog.html?view=dashboard",
            },
          },
        ]
      : []),
  ];
  const tabs = pages
    .filter((t) => t.views[view])
    .map((t) => {
      const button = document.createElement("button");
      button.type = "button";
      button.className = "tab";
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

  // ── Theme ─────────────────────────────────────────────────────────────────
  const radios = [...document.querySelectorAll(".theme input")];
  const showTheme = (mode) => {
    for (const r of radios) r.checked = r.value === mode;
  };
  document.querySelector(".theme").addEventListener("change", (e) => {
    theme.set(e.target.value);
  });

  // tenants.json gives each tenant's message with "$theme" where the
  // tenant's own value for the mode goes, for example Violentmonkey's
  // {"cmd": "SetOptions", "data": {"uiTheme": "$theme"}} with "" for system.
  const themeMessage = (spec, mode) =>
    JSON.parse(JSON.stringify(spec.message), (_, v) =>
      v === "$theme" ? spec.values[mode] : v,
    );
  const SYNCED = (id) => `userkit:theme-synced:${id}`;
  async function syncTenantThemes(mode) {
    await Promise.all(
      tenants
        .filter((t) => t.theme)
        .map(async (t) => {
          try {
            if (localStorage.getItem(SYNCED(t.id)) === mode) return;
          } catch {
            /* fall through and send */
          }
          try {
            await chrome.runtime.sendMessage(themeMessage(t.theme, mode));
            localStorage.setItem(SYNCED(t.id), mode);
          } catch (err) {
            // Not marked as done, so the next Userkit page tries again.
            console.warn(`Userkit could not set ${t.label}'s theme:`, err);
          }
        }),
    );
  }
  theme.onChange((mode) => {
    showTheme(mode);
    syncTenantThemes(mode);
  });
  showTheme(theme.get());
  syncTenantThemes(theme.get());

  let last = null;
  try {
    last = localStorage.getItem(STORE);
  } catch {
    /* storage may be unavailable */
  }
  const wanted = new URLSearchParams(location.search).get("tenant") || last;
  select(tabs.find((t) => t.tenant.id === wanted) || tabs[0]);
})();
