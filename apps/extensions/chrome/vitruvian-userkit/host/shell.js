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
  const urlParams = new URLSearchParams(location.search);
  const view = urlParams.get("view") === "dashboard" ? "dashboard" : "popup";
  const initialParams = urlParams.get("params") || "";
  const { config, theme } = globalThis.__userkit;
  const core = globalThis.__userkitCatalog;
  const { tenants } = config;
  const nav = document.querySelector("nav");
  const main = document.querySelector("main");
  const banner = document.querySelector(".setup-banner");
  const STORE = `userkit:last-tab:${view}`;
  const DISMISS_BANNER = "userkit:dismiss-userscripts-banner";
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
      button.tabIndex = -1;
      button.dataset.tenant = t.id;
      const label = document.createElement("span");
      label.className = "tab-label";
      label.textContent = t.tab;
      const count = document.createElement("span");
      count.className = "tab-count";
      count.hidden = true;
      button.append(label, count);
      nav.appendChild(button);
      return { tenant: t, button, count, frame: null };
    });

  let activeTab = null;
  let forwardedInitialParams = false;

  function setTabCount(id, value, title) {
    const tab = tabs.find((t) => t.tenant.id === id);
    if (!tab) return;
    const text = value == null ? "" : String(value).trim();
    const show = Boolean(text && text !== "0");
    tab.count.hidden = !show;
    tab.count.textContent = show ? text : "";
    tab.count.classList.toggle("active", show);
    if (title && show) tab.count.title = title;
    else tab.count.removeAttribute("title");
  }

  function select(tab, { persist = true } = {}) {
    if (!tab) return;
    activeTab = tab;
    for (const t of tabs) {
      const on = t === tab;
      t.button.setAttribute("aria-selected", String(on));
      t.button.tabIndex = on ? 0 : -1;
      if (on && !t.frame) {
        t.frame = document.createElement("iframe");
        const suffix =
          view === "dashboard" && !forwardedInitialParams
            ? initialParams + location.hash
            : "";
        if (view === "dashboard" && !forwardedInitialParams)
          forwardedInitialParams = true;
        t.frame.src = t.tenant.views[view] + suffix;
        t.frame.title = t.tenant.tab;
        main.appendChild(t.frame);
      }
      if (t.frame) t.frame.hidden = !on;
    }
    if (persist) {
      try {
        localStorage.setItem(STORE, tab.tenant.id);
      } catch {
        /* storage may be unavailable */
      }
    }
  }

  nav.addEventListener("click", (e) => {
    const button = e.target.closest("button.tab");
    const tab = tabs.find((t) => t.button === button);
    if (tab) select(tab);
  });

  // Standard ARIA tablist keyboard navigation.
  nav.addEventListener("keydown", (e) => {
    const idx = tabs.findIndex((t) => t.button === document.activeElement);
    if (idx < 0) return;
    let next = null;
    if (e.key === "ArrowRight") next = (idx + 1) % tabs.length;
    else if (e.key === "ArrowLeft")
      next = (idx - 1 + tabs.length) % tabs.length;
    else if (e.key === "Home") next = 0;
    else if (e.key === "End") next = tabs.length - 1;
    if (next == null) return;
    e.preventDefault();
    select(tabs[next]);
    tabs[next].button.focus();
  });

  // ── Open Dashboard button (popup only) ────────────────────────────────────
  const dashboardBtn = document.querySelector(".open-dashboard");
  if (dashboardBtn) {
    dashboardBtn.addEventListener("click", async () => {
      const tenantId = activeTab ? activeTab.tenant.id : tabs[0]?.tenant.id;
      const base = chrome.runtime.getURL("/userkit/shell.html");
      const target = `${base}?view=dashboard${tenantId ? `&tenant=${encodeURIComponent(tenantId)}` : ""}`;
      try {
        const existing = await chrome.tabs.query({
          url: `${base}?view=dashboard*`,
        });
        if (existing.length) {
          const hit = existing[0];
          await chrome.tabs.update(hit.id, { url: target, active: true });
          if (chrome.windows && hit.windowId != null) {
            await chrome.windows
              .update(hit.windowId, { focused: true })
              .catch(() => {});
          }
        } else {
          await chrome.tabs.create({ url: target });
        }
        window.close();
      } catch {
        chrome.tabs.create({ url: target });
      }
    });
  }

  // ── "Allow User Scripts" setup banner ─────────────────────────────────────
  function userScriptsAvailable() {
    try {
      return Boolean(
        chrome.userScripts && typeof chrome.userScripts.register === "function",
      );
    } catch {
      return false;
    }
  }
  function updateSetupBanner() {
    const enabled = userScriptsAvailable();
    document.documentElement.dataset.userScriptsAccess = enabled ? "on" : "off";
    let dismissed = false;
    try {
      dismissed = sessionStorage.getItem(DISMISS_BANNER) === "1";
    } catch {
      /* ignore */
    }
    banner.hidden = enabled || dismissed;
  }
  document
    .querySelector(".open-ext-settings")
    ?.addEventListener("click", () => {
      chrome.tabs.create({
        url: `chrome://extensions/?id=${chrome.runtime.id}`,
      });
      if (view === "popup") window.close();
    });
  document.querySelector(".dismiss-banner")?.addEventListener("click", () => {
    try {
      sessionStorage.setItem(DISMISS_BANNER, "1");
    } catch {
      /* ignore */
    }
    banner.hidden = true;
  });
  updateSetupBanner();
  addEventListener("focus", updateSetupBanner);
  document.addEventListener(
    "visibilitychange",
    () => document.visibilityState === "visible" && updateSetupBanner(),
  );

  // ── Messages from child frames ────────────────────────────────────────────
  addEventListener("message", (e) => {
    if (
      e.origin !== location.origin ||
      !e.data ||
      typeof e.data !== "object" ||
      !(HOST in e.data)
    )
      return;
    const op = e.data[HOST];
    if (op === "close") {
      window.close();
    } else if (op === "select-tab") {
      const target = tabs.find((t) => t.tenant.id === e.data.tenant);
      if (target) select(target);
    } else if (op === "catalog-count") {
      setTabCount("catalog", e.data.count, e.data.title);
    }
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

  // ── Per-tab counts (popup) ────────────────────────────────────────────────
  async function refreshTabCounts() {
    if (view !== "popup") return;
    let activePage = null;
    try {
      const [tab] = await chrome.tabs.query({
        active: true,
        lastFocusedWindow: true,
      });
      activePage = tab || null;
    } catch {
      /* ignore */
    }
    try {
      const counts = await chrome.runtime.sendMessage({
        [HOST]: "get-tab-badges",
        tabId: activePage?.id ?? null,
      });
      if (counts && typeof counts === "object") {
        for (const t of tenants) {
          setTabCount(t.id, counts[t.id], `${t.tab} active on this page`);
        }
      }
    } catch {
      /* service worker may be waking up */
    }
    // Show site-match count on Catalog right away from the cached verified index
    // if one is already present (without making any network request here).
    if (
      core &&
      config.catalog &&
      activePage?.url &&
      /^(https?|file):/.test(activePage.url)
    ) {
      try {
        const raw = JSON.parse(
          localStorage.getItem("userkit:catalog-cache") || "null",
        );
        if (
          raw &&
          raw.url === config.catalog.index &&
          (await core.verify(
            new TextEncoder().encode(raw.text),
            raw.sig,
            config.catalog.publicKey,
          ))
        ) {
          const index = core.parseIndex(raw.text);
          const siteMatches = index.items.filter(
            (i) => core.fit(i, activePage.url) === "site",
          ).length;
          if (siteMatches > 0) {
            setTabCount(
              "catalog",
              siteMatches,
              `${siteMatches} catalog item${siteMatches === 1 ? "" : "s"} for this site`,
            );
          }
        }
      } catch {
        /* cache missing or unreadable */
      }
    }
  }
  refreshTabCounts();

  // ── Initial tab selection ─────────────────────────────────────────────────
  // Explicit ?tenant= or last chosen tab wins. On a brand-new install with
  // nothing installed in either engine, start on Catalog instead of an empty
  // Styles screen so a first-time user sees ready-made items right away.
  async function hasAnyInstalled() {
    if (!core) return true;
    const checks = [
      core
        .askStylus("styles.getAll", [])
        .then((list) => Array.isArray(list) && list.length > 0)
        .catch(() => false),
      core
        .askViolentmonkey("GetData", { num: true })
        .then((res) => Boolean(res?.numbers?.scripts > 0))
        .catch(() => false),
    ];
    const timeout = new Promise((resolve) =>
      setTimeout(() => resolve(null), 400),
    );
    const res = await Promise.race([Promise.all(checks), timeout]);
    if (!res) return true;
    return res.some(Boolean);
  }

  let last = null;
  try {
    last = localStorage.getItem(STORE);
  } catch {
    /* storage may be unavailable */
  }
  const explicit = urlParams.get("tenant");
  const wanted = explicit || last;
  if (wanted) {
    select(tabs.find((t) => t.tenant.id === wanted) || tabs[0], {
      persist: Boolean(last),
    });
  } else {
    const catalogTab = tabs.find((t) => t.tenant.id === "catalog");
    if (catalogTab) {
      hasAnyInstalled().then((hasAny) => {
        if (activeTab) return; // user clicked a tab while we were checking
        select(hasAny ? tabs[0] : catalogTab, { persist: false });
      });
    } else {
      select(tabs[0], { persist: false });
    }
  }
})();
