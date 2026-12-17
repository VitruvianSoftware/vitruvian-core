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

// install.html?id=<item>: loads the signed catalog, downloads the item and
// checks it against the index's sha256, then opens the tenant's own install
// screen in this tab:
//   a script: Violentmonkey's ConfirmInstall with the checked code. Sent from
//     this tab, Violentmonkey replaces the tab with its confirm page.
//   a style: Stylus's install-usercss.html?updateUrl=<file>. Stylus downloads
//     the same file and keeps that address for updates.
// Either way the person reads the code and what it asks for before installing.
"use strict";

(async function () {
  const core = globalThis.__userkitCatalog;
  const { config } = globalThis.__userkit;
  const status = document.querySelector(".status");
  const hint = document.querySelector(".install-hint");
  const actions = document.querySelector(".install-actions");
  const say = (text, error = false) => {
    status.textContent = text;
    status.classList.toggle("error", error);
    if (hint) hint.hidden = error;
    if (actions) actions.hidden = !error;
    document.documentElement.dataset.installState = error ? "error" : "working";
  };

  document.querySelector(".retry-install")?.addEventListener("click", () => {
    location.reload();
  });
  document.querySelector(".back-to-catalog")?.addEventListener("click", () => {
    location.replace(
      chrome.runtime.getURL(
        "/userkit/shell.html?view=dashboard&tenant=catalog",
      ),
    );
  });

  try {
    const id = new URLSearchParams(location.search).get("id");
    const catalog = await core.loadCatalog({
      indexUrl: config.catalog.index,
      publicKey: config.catalog.publicKey,
    });
    const item = catalog.index.items.find((i) => i.id === id);
    if (!item)
      throw new Error(`The catalog has no item called ${JSON.stringify(id)}.`);
    say(`Checking ${item.name}…`);
    const { url, code } = await core.fetchItem(catalog, item);
    document.title = `Install ${item.name}`;
    if (item.kind === "script") {
      await core.askViolentmonkey("ConfirmInstall", { code, url, from: url });
    } else {
      location.replace(
        chrome.runtime.getURL(
          `/install-usercss.html?updateUrl=${encodeURIComponent(url)}`,
        ),
      );
    }
  } catch (err) {
    say(err.message, true);
  }
})();
