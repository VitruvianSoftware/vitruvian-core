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

// The Catalog tab: the signed Vitruvian Userkit catalog, with what fits the
// page you are on first, search, kind and tag filters, and an Install button
// that opens install.html for the item. Installed versions are asked of the
// tenants (Violentmonkey's GetScriptVer, Stylus's styles.find), so the button
// says Installed or Update.
"use strict";

(function () {
  const HOST = "__userkit";
  const DISMISS_INTRO = "userkit:dismiss-catalog-intro";
  const core = globalThis.__userkitCatalog;
  const { config } = globalThis.__userkit;
  const view =
    new URLSearchParams(location.search).get("view") === "dashboard"
      ? "dashboard"
      : "popup";
  document.body.classList.add(view);

  const list = document.querySelector(".list");
  const status = document.querySelector(".status");
  const search = document.querySelector(".search");
  const tagsBar = document.querySelector(".tags");
  const clearTagsBtn = document.querySelector(".clear-tags");
  const updatesBtn = document.querySelector(".updates-filter");
  const intro = document.querySelector(".intro");
  const template = document.getElementById("card");

  const state = {
    catalog: null,
    url: null,
    kind: "all",
    updatesOnly: false,
    tags: new Set(),
    query: "",
    installed: new Map(),
    installedChecked: false,
  };

  const PERMISSIONS = {
    "every site": {
      label: "Runs on every site",
      tip: "This item can run on any website you visit, not just one specific site.",
    },
    network: {
      label: "Reaches the network",
      tip: "Can send or fetch data from external websites.",
    },
    "page access": {
      label: "Reads the page's own scripts",
      tip: "Can interact with JavaScript code running on the page.",
    },
    clipboard: {
      label: "Writes to the clipboard",
      tip: "Can copy text to your clipboard.",
    },
    "opens tabs": {
      label: "Opens tabs",
      tip: "Can open new browser tabs.",
    },
    notifications: {
      label: "Shows notifications",
      tip: "Can display browser notifications.",
    },
    downloads: {
      label: "Downloads files",
      tip: "Can save files to your Downloads folder.",
    },
  };

  function setStatus(text, { error = false, title = "" } = {}) {
    status.textContent = text;
    status.classList.toggle("error", error);
    if (title) status.title = title;
    else status.removeAttribute("title");
  }

  function hasUpdate(item) {
    const have = state.installed.get(item.id);
    return Boolean(have && core.compareVersions(have, item.version) < 0);
  }

  function hasActiveFilters() {
    return (
      state.kind !== "all" ||
      state.updatesOnly ||
      state.tags.size > 0 ||
      state.query.trim().length > 0
    );
  }

  function clearFilters() {
    state.kind = "all";
    state.updatesOnly = false;
    state.tags.clear();
    state.query = "";
    search.value = "";
    const allRadio = document.querySelector('.kinds input[value="all"]');
    if (allRadio) allRadio.checked = true;
    updatesBtn.setAttribute("aria-pressed", "false");
    for (const b of tagsBar.querySelectorAll(".tag-filter"))
      b.setAttribute("aria-pressed", "false");
    clearTagsBtn.hidden = true;
    render();
  }

  function notifyShellCount() {
    if (!state.catalog || window.parent === window) return;
    const items = state.catalog.index.items;
    const updates = items.filter(hasUpdate).length;
    let count = 0;
    let title = "";
    if (view === "popup" && state.url) {
      const siteMatches = items.filter(
        (i) => core.fit(i, state.url) === "site",
      ).length;
      count = siteMatches + updates;
      const parts = [];
      if (siteMatches)
        parts.push(
          `${siteMatches} catalog item${siteMatches === 1 ? "" : "s"} for this site`,
        );
      if (updates)
        parts.push(`${updates} update${updates === 1 ? "" : "s"} available`);
      title = parts.join(" · ");
    } else if (updates > 0) {
      count = updates;
      title = `${updates} update${updates === 1 ? "" : "s"} available`;
    }
    try {
      window.parent.postMessage(
        { [HOST]: "catalog-count", count, title },
        location.origin,
      );
    } catch {
      /* standalone page */
    }
  }

  function updateIntro() {
    if (!intro) return;
    let dismissed = false;
    try {
      dismissed = localStorage.getItem(DISMISS_INTRO) === "1";
    } catch {
      /* ignore */
    }
    const anyInstalled = [...state.installed.values()].some(Boolean);
    intro.hidden = dismissed || !state.installedChecked || anyInstalled;
  }

  function updateUpdatesButton() {
    if (!state.catalog) {
      updatesBtn.hidden = true;
      return;
    }
    const count = state.catalog.index.items.filter(hasUpdate).length;
    if (count === 0) {
      state.updatesOnly = false;
      updatesBtn.hidden = true;
      updatesBtn.setAttribute("aria-pressed", "false");
      return;
    }
    updatesBtn.hidden = false;
    updatesBtn.textContent = `Updates (${count})`;
    updatesBtn.title = `Show the ${count} item${count === 1 ? "" : "s"} with updates`;
    updatesBtn.setAttribute("aria-pressed", String(state.updatesOnly));
  }

  // ── What is installed ─────────────────────────────────────────────────────
  async function installedVersion(item) {
    try {
      return await core.installedVersion(item);
    } catch {
      return null; // the tenant is not ready yet; the button says Install
    }
  }
  async function refreshInstalled() {
    if (!state.catalog) return;
    const items = state.catalog.index.items;
    const versions = await Promise.all(items.map(installedVersion));
    state.installed = new Map(items.map((item, i) => [item.id, versions[i]]));
    state.installedChecked = true;
    updateIntro();
    updateUpdatesButton();
    notifyShellCount();
    render();
  }

  function openTenantTab(kind) {
    const tenant = kind === "script" ? "vm" : "stylus";
    if (window.parent !== window) {
      try {
        window.parent.postMessage(
          { [HOST]: "select-tab", tenant },
          location.origin,
        );
        return;
      } catch {
        /* fall through to dashboard tab */
      }
    }
    chrome.tabs.create({
      url: chrome.runtime.getURL(
        `/userkit/shell.html?view=dashboard&tenant=${encodeURIComponent(tenant)}`,
      ),
    });
  }

  // ── Rendering ─────────────────────────────────────────────────────────────
  function card(item) {
    const node = template.content.firstElementChild.cloneNode(true);
    node.dataset.id = item.id;
    node.querySelector(".name").textContent = item.name;
    const kindEl = node.querySelector(".kind");
    kindEl.textContent = item.kind === "script" ? "Script" : "Style";
    kindEl.title =
      item.kind === "script"
        ? "Userscript — adds features or changes behavior (JavaScript)"
        : "User style — changes how pages look (CSS)";
    node.querySelector(".version").textContent = `v${item.version}`;
    node.querySelector(".description").textContent = item.description;

    const tagsEl = node.querySelector(".card-tags");
    if (item.tags.length) {
      for (const tag of item.tags)
        tagsEl.append(
          Object.assign(document.createElement("li"), { textContent: tag }),
        );
    } else {
      tagsEl.hidden = true;
    }

    const permsBox = node.querySelector(".permissions");
    const permsList = node.querySelector(".perm-list");
    if (item.review && item.review.length) {
      permsBox.hidden = false;
      for (const r of item.review) {
        const info = PERMISSIONS[r];
        permsList.append(
          Object.assign(document.createElement("li"), {
            textContent: info ? info.label : r,
            title: info ? info.tip : "",
          }),
        );
      }
    }

    node.querySelector(".meta").textContent =
      `${item.author} · ${item.license}`;
    if (item.try) {
      const a = node.querySelector(".try");
      a.href = item.try;
      a.hidden = false;
    }
    const button = node.querySelector(".install");
    const manageBtn = node.querySelector(".manage");
    const have = state.installed.get(item.id);
    if (have && core.compareVersions(have, item.version) >= 0) {
      button.textContent = "Installed";
      button.classList.add("installed");
      button.disabled = true;
      manageBtn.hidden = false;
      manageBtn.title = `Open the ${item.kind === "script" ? "Scripts" : "Styles"} tab to toggle, edit, or remove this item`;
      manageBtn.addEventListener("click", () => openTenantTab(item.kind));
    } else {
      button.textContent = have ? `Update to ${item.version}` : "Install";
      button.title =
        "Opens a review screen where you can inspect and confirm before installing";
      button.classList.add("btn-primary");
      button.addEventListener("click", () => install(item));
      if (have) {
        manageBtn.hidden = false;
        manageBtn.title = `Open the ${item.kind === "script" ? "Scripts" : "Styles"} tab`;
        manageBtn.addEventListener("click", () => openTenantTab(item.kind));
      }
    }
    return node;
  }

  function visible(item) {
    if (state.updatesOnly && !hasUpdate(item)) return false;
    if (state.kind === "installed") {
      if (!state.installed.get(item.id)) return false;
    } else if (state.kind !== "all" && item.kind !== state.kind) {
      return false;
    }
    if (state.tags.size && !item.tags.some((t) => state.tags.has(t)))
      return false;
    const q = state.query.trim().toLowerCase();
    return (
      !q ||
      `${item.name} ${item.description} ${item.tags.join(" ")}`
        .toLowerCase()
        .includes(q)
    );
  }

  function section(title) {
    return Object.assign(document.createElement("h2"), {
      className: "section",
      textContent: title,
    });
  }

  function render() {
    list.replaceChildren();
    if (!state.catalog) return;
    const items = state.catalog.index.items.filter(visible);
    if (!items.length) {
      const box = document.createElement("div");
      box.className = "empty";
      const p = document.createElement("p");
      p.textContent =
        state.kind === "installed" && !state.query.trim() && !state.tags.size
          ? "No catalog items installed yet."
          : "Nothing matches your current filters.";
      box.append(p);
      if (hasActiveFilters()) {
        const clear = document.createElement("button");
        clear.type = "button";
        clear.className = "btn btn-ghost btn-sm clear-filters";
        clear.textContent = "Clear filters";
        clear.addEventListener("click", clearFilters);
        box.append(clear);
      }
      list.append(box);
      return;
    }
    if (!state.url) {
      list.append(...items.map(card));
      return;
    }
    // On a page: what is made for it, then what works everywhere, then the rest.
    const host = new URL(state.url).hostname;
    const groups = [
      [`For ${host}`, items.filter((i) => core.fit(i, state.url) === "site")],
      [
        "Works on every site",
        items.filter((i) => core.fit(i, state.url) === "everywhere"),
      ],
      ["Everything else", items.filter((i) => !core.fit(i, state.url))],
    ];
    for (const [title, group] of groups) {
      if (!group.length) continue;
      list.append(section(title), ...group.map(card));
    }
  }

  function renderTags() {
    const tags = [
      ...new Set(state.catalog.index.items.flatMap((i) => i.tags)),
    ].sort();
    tagsBar.replaceChildren(
      ...tags.map((tag) => {
        const b = Object.assign(document.createElement("button"), {
          type: "button",
          className: "tag-filter",
          textContent: tag,
        });
        b.setAttribute("aria-pressed", String(state.tags.has(tag)));
        b.addEventListener("click", () => {
          if (state.tags.has(tag)) state.tags.delete(tag);
          else state.tags.add(tag);
          b.setAttribute("aria-pressed", String(state.tags.has(tag)));
          clearTagsBtn.hidden = state.tags.size === 0;
          render();
        });
        return b;
      }),
    );
    clearTagsBtn.hidden = state.tags.size === 0;
  }

  // ── Installing ────────────────────────────────────────────────────────────
  // install.html checks the item again and hands its own tab to the tenant's
  // install screen, so the person sees the code and what it asks for there.
  function install(item) {
    chrome.tabs.create({
      url: chrome.runtime.getURL(
        `/userkit/install.html?id=${encodeURIComponent(item.id)}`,
      ),
    });
  }

  // ── Loading ───────────────────────────────────────────────────────────────
  async function load(refresh = false) {
    setStatus(refresh ? "Checking the catalog…" : "Loading the catalog…");
    try {
      state.catalog = await core.loadCatalog({
        indexUrl: config.catalog.index,
        publicKey: config.catalog.publicKey,
        refresh,
      });
      const n = state.catalog.index.items.length;
      setStatus(
        state.catalog.stale
          ? `${state.catalog.stale} Showing the copy from earlier.`
          : `${n} verified item${n === 1 ? "" : "s"}`,
        {
          error: Boolean(state.catalog.stale),
          title: state.catalog.stale
            ? ""
            : "Reviewed and cryptographically verified by VitruvianSoftware",
        },
      );
      renderTags();
      notifyShellCount();
      render();
      document.documentElement.dataset.catalogReady = "1";
      await refreshInstalled();
    } catch (err) {
      setStatus(err.message, { error: true });
      document.documentElement.dataset.catalogReady = "error";
    }
  }

  document.querySelector(".kinds").addEventListener("change", (e) => {
    state.kind = e.target.value;
    state.updatesOnly = false;
    updatesBtn.setAttribute("aria-pressed", "false");
    render();
  });
  updatesBtn.addEventListener("click", () => {
    state.updatesOnly = !state.updatesOnly;
    updatesBtn.setAttribute("aria-pressed", String(state.updatesOnly));
    render();
  });
  clearTagsBtn.addEventListener("click", () => {
    state.tags.clear();
    for (const b of tagsBar.querySelectorAll(".tag-filter"))
      b.setAttribute("aria-pressed", "false");
    clearTagsBtn.hidden = true;
    render();
  });
  document.querySelector(".dismiss-intro")?.addEventListener("click", () => {
    try {
      localStorage.setItem(DISMISS_INTRO, "1");
    } catch {
      /* ignore */
    }
    intro.hidden = true;
  });
  search.addEventListener("input", () => {
    state.query = search.value;
    render();
  });
  search.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && search.value) {
      e.preventDefault();
      search.value = "";
      state.query = "";
      render();
    }
  });
  document
    .querySelector(".refresh")
    .addEventListener("click", () => load(true));
  // Back from an install screen: the buttons catch up.
  document.addEventListener(
    "visibilitychange",
    () => document.visibilityState === "visible" && refreshInstalled(),
  );
  addEventListener("focus", refreshInstalled);

  (async () => {
    if (view === "popup") {
      try {
        const [tab] = await chrome.tabs.query({
          active: true,
          lastFocusedWindow: true,
        });
        if (tab?.url && /^(https?|file):/.test(tab.url)) state.url = tab.url;
      } catch {
        /* no tab to fit: show everything */
      }
    }
    load();
  })();
})();
