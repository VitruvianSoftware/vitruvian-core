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
import http from "node:http";
import { launch, sleep, waitFor } from "./cdp.mjs";

const extension = process.argv[2];
if (!extension) {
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

const results = [];
function check(name, ok, detail) {
  results.push(ok);
  console.log(
    `${ok ? "PASS" : "FAIL"} ${name}${ok ? "" : ` — ${JSON.stringify(detail)}`}`,
  );
}

const server = http
  .createServer((_, res) => {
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
  const sw = await chrome.serviceWorker();
  await waitFor(() =>
    sw.evaluate(
      "!!(globalThis.__userkit?.views?.stylus && __userkit.views.vm)",
    ),
  );

  // Install a style through Stylus's own page API, and a script through Violentmonkey's.
  const manage = await chrome.open(`${X}/manage.html`);
  const style = await waitFor(() =>
    manage.evaluate(
      `API.usercss.install({sourceCode: ${JSON.stringify(STYLE)}}).then(s => s.name)`,
    ),
  );
  check("Stylus installs a style", style === "Userkit e2e", style);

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
  // installing it, which can land just after the page has loaded.
  const ran = await waitFor(
    () => site.evaluate("document.documentElement.dataset.userkit"),
    { timeout: 5000 },
  );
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

  // Userkit's own popup shows each tenant.
  const popup = await chrome.open(`${X}/userkit/shell.html?view=popup`);
  const tabs = await popup.evaluate(
    `[...document.querySelectorAll('nav button')].map(b => b.textContent)`,
  );
  check(
    "the popup has a tab per tenant",
    tabs.join() === "Styles,Scripts",
    tabs,
  );

  // Each tenant's page fills the popup while its tab shows (its own popup is
  // sized for a narrower toolbar popup of its own).
  const fills = async (tab) => {
    await popup.evaluate(
      `[...document.querySelectorAll('nav button')].find(b => b.textContent === ${JSON.stringify(tab)}).click()`,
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
} catch (err) {
  check("the run finished", false, String(err.stack || err));
} finally {
  chrome.close();
  server.close();
}

const failed = results.filter((ok) => !ok).length;
console.log(
  failed
    ? `${failed} of ${results.length} checks failed`
    : `all ${results.length} checks passed`,
);
process.exit(failed ? 1 : 0);
