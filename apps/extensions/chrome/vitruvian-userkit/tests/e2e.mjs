// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

// End to end, in a real Chrome: both tenants of an assembled Userkit work, and
// neither can see or break the other.
//
//   node tests/e2e.mjs <assembled extension dir>     (CHROME_BIN picks the browser)
import crypto from "node:crypto";
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import { launch, sleep, waitFor } from "./cdp.mjs";

const built = process.argv[2];
if (!built) {
  console.error("usage: e2e.mjs <assembled extension dir>");
  process.exit(2);
}

const PAGE_PORT = 8765;
const PAGE = `http://127.0.0.1:${PAGE_PORT}/`;
const STYLE = `/* ==UserStyle==
@name Userkit e2e
@namespace userkit.test
@version 1.0.0
==/UserStyle== */
@-moz-document domain("127.0.0.1") { body { background-color: rgb(1, 2, 3) !important; } }`;
const SCRIPT = `// ==UserScript==
// @name Userkit e2e
// @namespace userkit.test
// @match ${PAGE}*
// @grant none
// ==/UserScript==
document.documentElement.dataset.userkit = 'ran';`;

// ── A catalog for the Catalog tab, signed with a key made for this run ──────
// The built extension trusts the real catalog's key; a copy of it is pointed
// at this one instead (the same change tools/assemble.mjs --catalog-index and
// --catalog-key make).
const NS = "https://vitruviansoftware.dev/userkit/catalog";
const CATALOG_FILES = {
  "items/e2e-style/e2e-style.user.css": `/* ==UserStyle==
@name Userkit catalog e2e style
@namespace ${NS}
@version 1.0.0
@description Colours the test page's heading.
@author Userkit e2e
@license MIT
==/UserStyle== */
@-moz-document domain("127.0.0.1") { h1 { color: rgb(7, 8, 9) !important; } }
`,
  "items/e2e-script/e2e-script.user.js": `// ==UserScript==
// @name Userkit catalog e2e script
// @namespace ${NS}
// @version 1.0.0
// @description Marks the test page.
// @author Userkit e2e
// @license MIT
// @match ${PAGE}*
// @grant none
// ==/UserScript==
document.documentElement.dataset.catalog = 'ran';
`,
  "items/e2e-tampered/e2e-tampered.user.js": "// what the index lists\n",
};
const catalogItem = (id, kind, file) => ({
  id,
  kind,
  name: `Userkit catalog ${id.replace("e2e-", "e2e ")}`,
  description: "A test item.",
  version: "1.0.0",
  author: "Userkit e2e",
  license: "MIT",
  tags: ["developer"],
  file,
  sha256: crypto.createHash("sha256").update(CATALOG_FILES[file]).digest("hex"),
  size: CATALOG_FILES[file].length,
  sites: kind === "style" ? [{ domain: "127.0.0.1" }] : [{ match: `${PAGE}*` }],
  everywhere: false,
  review: id === "e2e-script" ? ["network"] : [],
});
const CATALOG_INDEX = Buffer.from(
  JSON.stringify({
    format: 1,
    items: [
      catalogItem(
        "e2e-script",
        "script",
        "items/e2e-script/e2e-script.user.js",
      ),
      catalogItem("e2e-style", "style", "items/e2e-style/e2e-style.user.css"),
      catalogItem(
        "e2e-tampered",
        "script",
        "items/e2e-tampered/e2e-tampered.user.js",
      ),
    ],
  }),
);
// Served after the index was signed: the tampered item's file changed.
CATALOG_FILES["items/e2e-tampered/e2e-tampered.user.js"] =
  "// changed after signing\n";
const catalogKey = crypto.generateKeyPairSync("ed25519");
const catalogSig = {
  value: `${crypto.sign(null, CATALOG_INDEX, catalogKey.privateKey).toString("base64")}\n`,
};

const extension = fs.mkdtempSync(path.join(os.tmpdir(), "userkit-e2e-ext-"));
fs.cpSync(built, extension, { recursive: true });
{
  const file = path.join(extension, "userkit/config.js");
  const text = fs.readFileSync(file, "utf8");
  const prefix = "(globalThis.__userkit ||= {}).config = ";
  const config = JSON.parse(text.slice(prefix.length, text.lastIndexOf(";")));
  config.catalog = {
    index: `${PAGE}catalog/index.json`,
    publicKey: Buffer.from(
      catalogKey.publicKey.export({ format: "jwk" }).x,
      "base64url",
    ).toString("base64"),
  };
  fs.writeFileSync(file, `${prefix}${JSON.stringify(config)};\n`);
}

const results = [];
function check(name, ok, detail) {
  results.push(ok);
  console.log(
    `${ok ? "PASS" : "FAIL"} ${name}${ok ? "" : ` — ${JSON.stringify(detail)}`}`,
  );
}

const server = http
  .createServer((req, res) => {
    const rel = new URL(req.url, PAGE).pathname.replace(/^\/catalog\//, "");
    if (req.url.startsWith("/catalog/")) {
      const body =
        rel === "index.json"
          ? CATALOG_INDEX
          : rel === "index.json.sig"
            ? catalogSig.value
            : CATALOG_FILES[rel];
      res.writeHead(body === undefined ? 404 : 200, {
        "content-type": "text/plain; charset=utf-8",
      });
      return res.end(body ?? "not found");
    }
    res.setHeader("content-type", "text/html");
    res.end(
      "<!doctype html><title>Userkit e2e</title><body><h1>hello</h1></body>",
    );
  })
  .listen(PAGE_PORT, "127.0.0.1");

// A dark operating system, so "system" (Userkit's default theme) has to
// resolve to dark, and picking "light" visibly changes it.
const chrome = await launch({ extension, args: ["--force-dark-mode"] });
const X = chrome.origin;
try {
  const sw = await chrome.serviceWorker();
  await waitFor(() =>
    sw.evaluate(
      "!!(globalThis.__userkit?.views?.stylus && __userkit.views.vm)",
    ),
  );

  // Before turning on "Allow User Scripts" and with nothing installed:
  // the setup banner shows and a fresh install opens on the Catalog tab.
  const firstRun = await chrome.open(`${X}/userkit/shell.html?view=popup`);
  const firstRunState = await waitFor(
    () =>
      firstRun.evaluate(`(() => {
        const selected = document.querySelector('nav button[aria-selected="true"]')?.dataset.tenant;
        const bannerVisible = !document.querySelector('.setup-banner').hidden;
        if (!selected) return null;
        return JSON.stringify({ selected, bannerVisible, access: document.documentElement.dataset.userScriptsAccess });
      })()`),
    { timeout: 10000 },
  );
  check(
    "first run: shows the Allow User Scripts setup banner and starts on Catalog when empty",
    firstRunState ===
      JSON.stringify({
        selected: "catalog",
        bannerVisible: true,
        access: "off",
      }),
    firstRunState,
  );

  // A person turns on "Allow User Scripts" for the extension; the test does it the same way.
  const extensions = await chrome.open("chrome://extensions/");
  // The page's private API appears once its WebUI has started, which can lag the load event.
  const ready = await waitFor(
    () => extensions.evaluate("!!globalThis.chrome?.developerPrivate"),
    {
      timeout: 20000,
    },
  );
  if (!ready) {
    throw new Error(
      `chrome://extensions has no developerPrivate API (page ${await extensions.evaluate("location.href")}, ` +
        `${await extensions.evaluate("navigator.userAgent")})`,
    );
  }
  await extensions.evaluate(
    `chrome.developerPrivate.updateExtensionConfiguration({extensionId: ${JSON.stringify(chrome.id)}, userScriptsAccess: true})`,
  );
  // Once enabled, the setup banner clears itself on reload / focus.
  const afterAccess = await chrome.open(`${X}/userkit/shell.html?view=popup`);
  const bannerCleared = await waitFor(
    () =>
      afterAccess.evaluate(
        "document.documentElement.dataset.userScriptsAccess === 'on' && document.querySelector('.setup-banner').hidden",
      ),
    { timeout: 8000 },
  );
  check(
    "setup banner hides automatically once Allow User Scripts is enabled",
    bannerCleared === true,
    bannerCleared,
  );

  // Install a script first (0 styles, 1 script) and verify a fresh popup sees
  // the installed script and does not fall back to the empty-state Catalog tab.
  const options = await chrome.open(`${X}/options/index.html`);
  const installed = await options.evaluate(`new Promise((resolve, reject) => {
    const id = 987654;
    navigator.serviceWorker.addEventListener('message', e => e.data?.id === id && resolve(e.data.res?.update?.message || JSON.stringify(e.data)));
    navigator.serviceWorker.controller.postMessage({ id, msg: { cmd: 'ParseScript', data: { code: ${JSON.stringify(SCRIPT)} } } });
    setTimeout(() => reject(new Error('Violentmonkey did not answer')), 10000);
  })`);
  check(
    "Violentmonkey installs a script",
    installed === "Script installed.",
    installed,
  );
  const scriptOnlyPopup = await chrome.open(
    `${X}/userkit/shell.html?view=popup`,
  );
  const scriptOnlySelected = await waitFor(
    () =>
      scriptOnlyPopup.evaluate(
        "document.querySelector('nav button[aria-selected=\"true\"]')?.dataset.tenant",
      ),
    { timeout: 8000 },
  );
  check(
    "with a script installed (0 styles), popup opens on the tenant tab instead of Catalog",
    scriptOnlySelected === "stylus",
    scriptOnlySelected,
  );

  // Install a style through Stylus's own page API.
  const manage = await chrome.open(`${X}/manage.html`);
  const style = await waitFor(() =>
    manage.evaluate(
      `API.usercss.install({sourceCode: ${JSON.stringify(STYLE)}}).then(s => s.name)`,
    ),
  );
  check("Stylus installs a style", style === "Userkit e2e", style);

  // Both apply to an ordinary web page.
  const site = await chrome.open(PAGE);
  const background = await waitFor(
    () =>
      site.evaluate(
        'getComputedStyle(document.body).backgroundColor === "rgb(1, 2, 3)" && "rgb(1, 2, 3)"',
      ),
    { timeout: 8000 },
  );
  check(
    "the style applies to the page",
    background === "rgb(1, 2, 3)",
    background,
  );
  // Violentmonkey registers the new script with chrome.userScripts after
  // installing it, which can land just after the page has loaded. A script
  // registered after a page loaded runs from that page's next load, so wait,
  // and if it has not run, load the page once more.
  const marker = () =>
    site.evaluate("document.documentElement.dataset.userkit");
  let ran = await waitFor(marker, { timeout: 3000 });
  if (ran !== "ran") {
    await site.evaluate("location.reload()").catch(() => {});
    ran = await waitFor(marker, { timeout: 5000 });
  }
  check("the script runs on the page", ran === "ran", ran);

  // Stylus's popup asks the page's content script whether it is there; with
  // Violentmonkey's script on the same page, the answer must still reach Stylus.
  const sw0 = await chrome.serviceWorker();
  const ping = await sw0.evaluate(`(async () => {
    const [tab] = await chrome.tabs.query({ url: "${PAGE}*" });
    const reply = await __userkit.views.stylus.chrome.tabs.sendMessage(tab.id, { data: { method: "ping" } }, { frameId: 0 });
    return JSON.stringify(reply ?? null);
  })()`);
  check(
    "Stylus can reach its content script on the page",
    ping === '{"data":true}',
    ping,
  );

  // Userkit's own popup shows each tenant, then the Catalog, plus the Dashboard button.
  const popup = await chrome.open(`${X}/userkit/shell.html?view=popup`);
  const tabs = await popup.evaluate(
    `[...document.querySelectorAll('nav button .tab-label')].map(b => b.textContent)`,
  );
  check(
    "the popup has a tab per tenant, and the Catalog",
    tabs.join() === "Styles,Scripts,Catalog",
    tabs,
  );
  const hasDashboardBtn = await popup.evaluate(
    "getComputedStyle(document.querySelector('.open-dashboard')).display !== 'none'",
  );
  check(
    "the popup header has an Open Dashboard button",
    hasDashboardBtn === true,
    hasDashboardBtn,
  );

  // Each tenant's page fills the popup while its tab shows (its own popup is
  // sized for a narrower toolbar popup of its own).
  const fills = async (tab) => {
    await popup.evaluate(
      `[...document.querySelectorAll('nav button')].find(b => b.querySelector('.tab-label').textContent === ${JSON.stringify(tab)}).click()`,
    );
    return waitFor(() =>
      popup.evaluate(`(() => {
        const f = [...document.querySelectorAll('main iframe')].find(f => !f.hidden);
        const html = f?.contentDocument?.documentElement;
        return !!html && html.dataset.userkitFramed !== undefined && html.getBoundingClientRect().width === f.getBoundingClientRect().width;
      })()`),
    );
  };
  const fillStyles = await fills("Styles");
  const fillScripts = await fills("Scripts");
  check(
    "each tenant's popup fills Userkit's popup",
    fillStyles && fillScripts,
    { Styles: fillStyles, Scripts: fillScripts },
  );

  // Theme. Both tenants' frames exist now.
  const frames = (expr) =>
    popup.evaluate(`(() => {
      const [stylus, vm] = [...document.querySelectorAll('main iframe')].map(f => f.contentDocument);
      const ground = d => { const [r, g, b] = getComputedStyle(d.body).backgroundColor.match(/\\d+/g).map(Number); return r + g + b < 384 ? 'dark' : 'light'; };
      return ${expr};
    })()`);
  const themeNow = () =>
    frames(`JSON.stringify({
      shell: document.documentElement.dataset.theme + '/' + document.documentElement.dataset.uiTheme,
      shellGround: ground(document),
      stylus: stylus.documentElement.dataset.uiTheme + '/' + ground(stylus),
      vm: ground(vm),
    })`);
  const dark = JSON.stringify({
    shell: "system/dark",
    shellGround: "dark",
    stylus: "dark/dark",
    vm: "dark",
  });
  const systemTheme =
    (await waitFor(async () => (await themeNow()) === dark && dark, {
      timeout: 8000,
    })) || (await themeNow());
  check(
    "theme: by default Userkit and both tenants follow a dark system",
    systemTheme === dark,
    systemTheme,
  );
  await popup.evaluate(
    `document.querySelector('.theme input[value="light"]').click()`,
  );
  const light = JSON.stringify({
    shell: "light/light",
    shellGround: "light",
    stylus: "light/light",
    vm: "light",
  });
  const pinned =
    (await waitFor(async () => (await themeNow()) === light && light, {
      timeout: 8000,
    })) || (await themeNow());
  check(
    "theme: picking Light turns Userkit and both tenants light",
    pinned === light,
    pinned,
  );

  // ── The Catalog tab ──────────────────────────────────────────────────────
  const catalogTab = await chrome.open(
    `${X}/userkit/catalog.html?view=dashboard`,
  );
  await waitFor(
    () => catalogTab.evaluate("document.documentElement.dataset.catalogReady"),
    { timeout: 10000 },
  );
  const listed = await catalogTab.evaluate(
    "[...document.querySelectorAll('.card')].map(c => c.dataset.id).sort().join()",
  );
  check(
    "catalog: the Catalog tab lists the signed catalog",
    listed === "e2e-script,e2e-style,e2e-tampered",
    listed,
  );

  // A script: install.html checks it, then Violentmonkey's confirm page takes the tab.
  const scriptTab = await chrome.open(
    `${X}/userkit/install.html?id=e2e-script`,
  );
  const confirmReady = await waitFor(
    () =>
      scriptTab.evaluate(
        "location.pathname === '/confirm/index.html' && !!document.querySelector('#confirm:not([disabled])')",
      ),
    { timeout: 15000 },
  );
  check(
    "catalog: Install opens Violentmonkey's confirm page for a script",
    confirmReady === true,
    await scriptTab.evaluate(
      "location.href + ' ' + document.body.innerText.slice(0, 200)",
    ),
  );
  await scriptTab.evaluate("document.querySelector('#confirm').click()");
  const scriptVersion = await waitFor(
    () =>
      catalogTab.evaluate(
        `chrome.runtime.sendMessage({ cmd: 'GetScriptVer', data: { meta: { name: 'Userkit catalog e2e script', namespace: '${NS}' } } }).then(r => r[0])`,
      ),
    { timeout: 10000 },
  );
  check(
    "catalog: the script is installed, from the catalog",
    scriptVersion === "1.0.0",
    scriptVersion,
  );

  // A style: Stylus's own install page, which downloads the item from the catalog.
  const styleTab = await chrome.open(`${X}/userkit/install.html?id=e2e-style`);
  const styleReady = await waitFor(
    () =>
      styleTab.evaluate(
        "location.pathname === '/install-usercss.html' && !!document.querySelector('button.install') && getComputedStyle(document.querySelector('button.install')).display !== 'none'",
      ),
    { timeout: 15000 },
  );
  check(
    "catalog: Install opens Stylus's install page for a style",
    styleReady === true,
    await styleTab.evaluate("location.href"),
  );
  await styleTab.evaluate("document.querySelector('button.install').click()");
  const styleUpdateUrl = await waitFor(
    () =>
      catalogTab.evaluate(
        `chrome.runtime.sendMessage({ data: { method: 'invokeAPI', path: 'styles.find', args: [{ name: 'Userkit catalog e2e style', namespace: '${NS}' }, 'usercssData'] } }).then(r => r?.data?.updateUrl)`,
      ),
    { timeout: 10000 },
  );
  check(
    "catalog: the style is installed and updates from the catalog",
    styleUpdateUrl === `${PAGE}catalog/items/e2e-style/e2e-style.user.css`,
    styleUpdateUrl,
  );

  const applied = await chrome.open(PAGE);
  const both = await waitFor(
    () =>
      applied.evaluate(
        "getComputedStyle(document.querySelector('h1')).color === 'rgb(7, 8, 9)' && document.documentElement.dataset.catalog === 'ran' && 'both'",
      ),
    { timeout: 8000 },
  );
  check(
    "catalog: both installed items work on the page",
    both === "both",
    await applied.evaluate(
      "[getComputedStyle(document.querySelector('h1')).color, document.documentElement.dataset.catalog]",
    ),
  );

  await catalogTab.evaluate("dispatchEvent(new Event('focus'))");
  const buttons = await waitFor(
    async () => {
      const b = await catalogTab.evaluate(
        "[...document.querySelectorAll('.card')].map(c => c.dataset.id + '=' + c.querySelector('.install').textContent).sort().join()",
      );
      return (
        b.includes("e2e-script=Installed") &&
        b.includes("e2e-style=Installed") &&
        b
      );
    },
    { timeout: 8000 },
  );
  check(
    "catalog: the cards show what is installed",
    buttons === "e2e-script=Installed,e2e-style=Installed,e2e-tampered=Install",
    buttons,
  );

  const catalogUx = await catalogTab.evaluate(`(() => {
    const scriptCard = document.querySelector('.card[data-id="e2e-script"]');
    const permVisible = !scriptCard.querySelector('.permissions').hidden;
    const permText = scriptCard.querySelector('.perm-list li')?.textContent;
    const manageVisible = !scriptCard.querySelector('.manage').hidden;
    // Installed filter shows only the 2 installed items
    document.querySelector('.kinds input[value="installed"]').click();
    const installedIds = [...document.querySelectorAll('.card')].map(c => c.dataset.id).sort().join();
    // Searching for nonsense shows Clear filters; clicking it restores all 3 items
    const search = document.querySelector('.search');
    search.value = 'no-match-xyz';
    search.dispatchEvent(new Event('input'));
    const clearBtn = document.querySelector('.clear-filters');
    const hadClear = !!clearBtn;
    if (clearBtn) clearBtn.click();
    const restoredCount = document.querySelectorAll('.card').length;
    return JSON.stringify({ permVisible, permText, manageVisible, installedIds, hadClear, restoredCount });
  })()`);
  check(
    "catalog UX: permissions are separated, Installed/Manage work, and Clear filters resets",
    catalogUx ===
      JSON.stringify({
        permVisible: true,
        permText: "Reaches the network",
        manageVisible: true,
        installedIds: "e2e-script,e2e-style",
        hadClear: true,
        restoredCount: 3,
      }),
    catalogUx,
  );

  // Clicking Manage on an installed Catalog card inside the shell switches to its tenant tab.
  const dash = await chrome.open(
    `${X}/userkit/shell.html?view=dashboard&tenant=catalog`,
  );
  await waitFor(
    () =>
      dash.evaluate(
        "!![...document.querySelectorAll('main iframe')].find(f => !f.hidden)?.contentDocument?.querySelector('.card[data-id=\"e2e-script\"] .manage:not([hidden])')",
      ),
    { timeout: 10000 },
  );
  await dash.evaluate(
    "[...document.querySelectorAll('main iframe')].find(f => !f.hidden).contentDocument.querySelector('.card[data-id=\"e2e-script\"] .manage').click()",
  );
  const manageSwitched = await waitFor(
    () =>
      dash.evaluate(
        "document.querySelector('nav button[aria-selected=\"true\"]')?.dataset.tenant === 'vm'",
      ),
    { timeout: 5000 },
  );
  check(
    "catalog: Manage on an installed card switches to its tenant tab in Userkit",
    manageSwitched === true,
    manageSwitched,
  );

  // A file that is not the one the index lists is never handed to a tenant, and
  // install.html shows recovery actions (Try again / Back to Catalog).
  const tamperedTab = await chrome.open(
    `${X}/userkit/install.html?id=e2e-tampered`,
  );
  const refused = await waitFor(
    () =>
      tamperedTab.evaluate(
        "document.documentElement.dataset.installState === 'error' && JSON.stringify({ text: document.querySelector('.status').textContent, retry: !document.querySelector('.install-actions').hidden && !!document.querySelector('.retry-install') && !!document.querySelector('.back-to-catalog') })",
      ),
    { timeout: 8000 },
  );
  const refusedObj = refused ? JSON.parse(refused) : {};
  check(
    "catalog: a file that does not match the index is refused with recovery buttons",
    /not the file the catalog lists/.test(refusedObj.text || "") &&
      refusedObj.retry === true,
    refused,
  );

  // An index whose signature does not check out is not used.
  catalogSig.value = `${crypto.sign(null, Buffer.from("something else"), catalogKey.privateKey).toString("base64")}\n`;
  await catalogTab.evaluate("document.querySelector('.refresh').click()");
  const refusedIndex = await waitFor(
    () =>
      catalogTab.evaluate(
        "document.querySelector('.status.error')?.textContent",
      ),
    { timeout: 8000 },
  );
  check(
    "catalog: a catalog with a bad signature is refused (the checked copy stays)",
    /signature does not check out/.test(refusedIndex || "") &&
      /copy from earlier/.test(refusedIndex || ""),
    refusedIndex,
  );

  // Shared resources, from the service worker.
  const view = (id) => `__userkit.views.${id}`;
  const offscreen = await sw.evaluate(`(async () => {
    await ${view("stylus")}.chrome.offscreen.createDocument({ url: '/offscreen.html', reasons: ['DOM_PARSER'], justification: 'test' });
    await ${view("vm")}.chrome.offscreen.createDocument({ url: chrome.runtime.getURL('offscreen/index.html'), reasons: ['BLOBS'], justification: 'test' });
    const paths = list => list.map(c => new URL(c.url).pathname).sort();
    const opts = { includeUncontrolled: true, type: 'window' };
    return {
      documents: (await chrome.runtime.getContexts({ contextTypes: ['OFFSCREEN_DOCUMENT'] })).map(c => new URL(c.documentUrl).pathname).sort(),
      stylus: paths(await ${view("stylus")}.global.clients.matchAll(opts)),
      vm: paths(await ${view("vm")}.global.clients.matchAll(opts)),
    };
  })()`);
  check(
    "both tenants share one offscreen document",
    offscreen.documents.join() ===
      "/offscreen.html,/offscreen/index.html,/userkit/offscreen.html",
    offscreen.documents,
  );
  check(
    "each tenant sees only its own pages",
    offscreen.stylus.every(
      (p) => !/^\/(popup|options|confirm|offscreen|userkit)\//.test(p),
    ) &&
      offscreen.vm.every((p) =>
        /^\/(popup|options|confirm|offscreen)\//.test(p),
      ),
    offscreen,
  );

  const badge = await sw.evaluate(`(async () => {
    const [tab] = await chrome.tabs.query({ url: '${PAGE}*' });
    await ${view("stylus")}.chrome.action.setBadgeText({ tabId: tab.id, text: '2' });
    await ${view("vm")}.chrome.action.setBadgeText({ tabId: tab.id, text: '3' });
    return chrome.action.getBadgeText({ tabId: tab.id });
  })()`);
  check("the toolbar badge adds both tenants' counts", badge === "5", badge);

  const tabCounts = await popup.evaluate(`(async () => {
    const [tab] = await chrome.tabs.query({ url: '${PAGE}*' });
    const withTab = await chrome.runtime.sendMessage({ __userkit: 'get-tab-badges', tabId: tab.id });
    const noTab = await chrome.runtime.sendMessage({ __userkit: 'get-tab-badges', tabId: null });
    window.postMessage('primitive-payload', location.origin);
    return JSON.stringify({ withTab, noTab });
  })()`);
  check(
    "the popup can read per-tenant tab counts from the host (including null tabId)",
    tabCounts ===
      JSON.stringify({
        withTab: { stylus: "2", vm: "3" },
        noTab: { stylus: "", vm: "" },
      }),
    tabCounts,
  );

  const isolation = await sw.evaluate(`(async () => {
    const s = ${view("stylus")}.chrome, v = ${view("vm")}.chrome;
    await s.storage.local.set({ shared: 'stylus' });
    await v.storage.local.set({ shared: 'vm' });
    const ids = async c => (await c.declarativeNetRequest.getDynamicRules()).map(r => r.id);
    return {
      stylus: (await s.storage.local.get('shared')).shared,
      vm: (await v.storage.local.get('shared')).shared,
      session: Object.keys(await chrome.storage.session.get(null)).filter(k => k.endsWith(':init')).sort(),
      stylusRules: await ids(s),
      vmRules: await ids(v),
    };
  })()`);
  check(
    "storage is private to each tenant",
    isolation.stylus === "stylus" && isolation.vm === "vm",
    isolation,
  );
  check(
    "both tenants keep their own session start marker",
    isolation.session.join() === "stylus:init,vm:init",
    isolation.session,
  );
  check(
    "each tenant sees only its own network rules",
    isolation.stylusRules.length > 0 &&
      isolation.vmRules.length > 0 &&
      !isolation.stylusRules.some((id) => isolation.vmRules.includes(id)),
    isolation,
  );

  await sleep(500);
  const errors =
    await extensions.evaluate(`chrome.developerPrivate.getExtensionsInfo()
    .then(list => list.find(e => e.id === ${JSON.stringify(chrome.id)}).runtimeErrors.map(e => e.message + ' @ ' + e.source))`);
  check("Chrome recorded no runtime errors", errors.length === 0, errors);

  // Turn on Developer mode + error collection and reload so Chrome evaluates
  // manifest.json the same way it does on an unpacked Developer-mode install
  // (catches MV2-only permissions like webRequestBlocking).
  await extensions.evaluate(
    `chrome.developerPrivate.updateProfileConfiguration({inDeveloperMode: true})`,
  );
  await extensions.evaluate(
    `chrome.developerPrivate.updateExtensionConfiguration({extensionId: ${JSON.stringify(chrome.id)}, errorCollection: true})`,
  );
  await extensions.evaluate(
    `chrome.developerPrivate.reload(${JSON.stringify(chrome.id)}, {failQuietly: true})`,
  );
  const manifestErrors =
    await extensions.evaluate(`chrome.developerPrivate.getExtensionsInfo()
    .then(list => list.find(e => e.id === ${JSON.stringify(chrome.id)}).manifestErrors.map(e => e.message))`);
  check(
    "Chrome recorded no manifest warnings or errors",
    manifestErrors.length === 0,
    manifestErrors,
  );
} catch (err) {
  check("the run finished", false, String(err.stack || err));
} finally {
  chrome.close();
  server.close();
  fs.rmSync(extension, { recursive: true, force: true });
}

const failed = results.filter((ok) => !ok).length;
console.log(
  failed
    ? `${failed} of ${results.length} checks failed`
    : `all ${results.length} checks passed`,
);
process.exit(failed ? 1 : 0);
