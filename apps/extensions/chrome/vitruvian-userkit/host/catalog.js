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
  const template = document.getElementById("card");

  const state = {
    catalog: null,
    url: null,
    kind: "all",
    tags: new Set(),
    query: "",
    installed: new Map(),
  };

  const LABELS = {
    "every site": "Runs on every site",
    network: "Reaches the network",
    "page access": "Reads the page's own scripts",
    clipboard: "Writes to the clipboard",
    "opens tabs": "Opens tabs",
    notifications: "Shows notifications",
    downloads: "Downloads files",
  };

  function setStatus(text, error = false) {
    status.textContent = text;
    status.classList.toggle("error", error);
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
    render();
  }

  // ── Rendering ─────────────────────────────────────────────────────────────
  function card(item) {
    const node = template.content.firstElementChild.cloneNode(true);
    node.dataset.id = item.id;
    node.querySelector(".name").textContent = item.name;
    node.querySelector(".kind").textContent =
      item.kind === "script" ? "Script" : "Style";
    node.querySelector(".version").textContent = `v${item.version}`;
    node.querySelector(".description").textContent = item.description;
    const labels = node.querySelector(".labels");
    for (const tag of item.tags)
      labels.append(
        Object.assign(document.createElement("li"), { textContent: tag }),
      );
    for (const r of item.review) {
      labels.append(
        Object.assign(document.createElement("li"), {
          className: "review",
          textContent: LABELS[r] || r,
        }),
      );
    }
    node.querySelector(".meta").textContent =
      `${item.author} · ${item.license}`;
    if (item.try) {
      const a = node.querySelector(".try");
      a.href = item.try;
      a.hidden = false;
    }
    const button = node.querySelector(".install");
    const have = state.installed.get(item.id);
    if (have && core.compareVersions(have, item.version) >= 0) {
      button.textContent = "Installed";
      button.classList.add("installed");
      button.disabled = true;
    } else {
      button.textContent = have ? `Update to ${item.version}` : "Install";
      button.classList.add("btn-primary");
      button.addEventListener("click", () => install(item));
    }
    return node;
  }

  function visible(item) {
    if (state.kind !== "all" && item.kind !== state.kind) return false;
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
      list.append(
        Object.assign(document.createElement("p"), {
          className: "empty",
          textContent: "Nothing matches.",
        }),
      );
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
        b.setAttribute("aria-pressed", "false");
        b.addEventListener("click", () => {
          if (state.tags.has(tag)) state.tags.delete(tag);
          else state.tags.add(tag);
          b.setAttribute("aria-pressed", String(state.tags.has(tag)));
          render();
        });
        return b;
      }),
    );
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
          : `${n} styles and scripts · signed`,
        !!state.catalog.stale,
      );
      renderTags();
      render();
      document.documentElement.dataset.catalogReady = "1";
      await refreshInstalled();
    } catch (err) {
      setStatus(err.message, true);
      document.documentElement.dataset.catalogReady = "error";
    }
  }

  document.querySelector(".kinds").addEventListener("change", (e) => {
    state.kind = e.target.value;
    render();
  });
  search.addEventListener("input", () => {
    state.query = search.value;
    render();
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
