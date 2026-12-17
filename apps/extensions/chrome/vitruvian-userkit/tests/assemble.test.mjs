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

// tools/assemble.mjs on two small fake upstream builds: what it writes, and
// that it stops rather than guesses.
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import vm from "node:vm";
import {
  assemble,
  injectShim,
  parseArgs,
  prefixMessageRefs,
  wrapServiceWorker,
} from "../tools/assemble.mjs";

const write = (dir, rel, data) => {
  fs.mkdirSync(path.dirname(path.join(dir, rel)), { recursive: true });
  fs.writeFileSync(
    path.join(dir, rel),
    typeof data === "string" ? data : JSON.stringify(data),
  );
};

function fakeDists(extra = {}) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "userkit-"));
  const stylus = path.join(root, "stylus");
  const vmDir = path.join(root, "vm");
  write(stylus, "manifest.json", {
    manifest_version: 3,
    name: "Stylus",
    version: "2.4.19",
    key: "STORE-KEY",
    minimum_chrome_version: "128",
    permissions: ["storage", "offscreen", "webRequestBlocking"],
    host_permissions: ["<all_urls>"],
    background: { service_worker: "sw.js" },
    commands: {
      _execute_action: {},
      reload: { description: "__MSG_reload__" },
    },
    content_scripts: [{ matches: ["<all_urls>"], js: ["js/apply.js"] }],
    default_locale: "en",
    ...extra.stylus,
  });
  write(stylus, "sw.js", '"use strict";\nself.ok = 1;');
  write(
    stylus,
    "manage.html",
    '<!doctype html><html><head><script src="/js/manage.js"></script></head></html>',
  );
  write(stylus, "js/apply.js", "");
  write(stylus, "_locales/en/messages.json", {
    extName: { message: "Stylus" },
    reload: { message: "Reload" },
  });
  write(vmDir, "manifest.json", {
    manifest_version: 3,
    name: "Violentmonkey",
    version: "2.50.1",
    minimum_chrome_version: "135.0",
    incognito: "split",
    permissions: ["storage", "userScripts"],
    optional_permissions: ["downloads"],
    background: { service_worker: "sw.js" },
    commands: { dashboard: { description: "__MSG_menuDashboard__" } },
    default_locale: "en",
  });
  write(vmDir, "sw.js", "self.ok = 2;");
  write(
    vmDir,
    "options/index.html",
    '<!doctype html><title>x</title><script src="/options/index.js"></script>',
  );
  write(vmDir, "_locales/en/messages.json", {
    extName: { message: "Violentmonkey" },
  });
  if (extra.clash) write(vmDir, "js/apply.js", "");
  const designSystem = path.join(root, "design-system");
  write(
    designSystem,
    "tokens.css",
    '@font-face { src: url("./fonts/plex.woff2") format("woff2"); }\n' +
      ".brand-medallion { background-image: url('./brand/medallion.png'); }\n",
  );
  write(designSystem, "fonts/plex.woff2", "font");
  write(designSystem, "fonts/OFL.txt", "OFL");
  write(designSystem, "brand/medallion.png", "png");
  write(designSystem, "brand/vitruvian-mark.svg", "<svg/>");
  write(designSystem, "Button.tsx", "not shipped");
  return { out: path.join(root, "out"), stylus, vm: vmDir, designSystem };
}

const run = (d, version = "1.2.3") =>
  assemble({
    out: d.out,
    version,
    dist: { stylus: d.stylus, vm: d.vm },
    designSystem: d.designSystem,
  });
const read = (d, rel) => fs.readFileSync(path.join(d.out, rel), "utf8");

test("manifest: Userkit owns name, action and options; tenants contribute permissions and scripts", () => {
  const d = fakeDists();
  const { manifest } = run(d);
  assert.equal(manifest.version, "1.2.3");
  assert.equal(manifest.background.service_worker, "sw.js");
  assert.match(manifest.action.default_popup, /^userkit\/shell\.html/);
  assert.deepEqual(manifest.permissions, [
    "offscreen",
    "storage",
    "userScripts",
  ]);
  assert.deepEqual(manifest.optional_permissions, ["downloads"]);
  assert.equal(manifest.minimum_chrome_version, "135");
  assert.equal(manifest.incognito, "split");
  assert.deepEqual(manifest.content_scripts, [
    { matches: ["<all_urls>"], js: ["js/apply.js"] },
  ]);
  assert.equal(
    manifest.permissions.includes("webRequestBlocking"),
    false,
    "MV2-only webRequestBlocking must be stripped so Chrome shows no manifest warning",
  );
  assert.equal(
    "key" in manifest,
    false,
    "an upstream's Web Store key must not carry over",
  );
  assert.doesNotMatch(
    read(d, "userkit/config.js"),
    /STORE-KEY/,
    "nor reach a tenant through getManifest()",
  );
  assert.deepEqual(Object.keys(manifest.commands), [
    "_execute_action",
    "stylus_reload",
    "vm_dashboard",
  ]);
  assert.equal(
    manifest.commands.vm_dashboard.description,
    "__MSG_vm_menuDashboard__",
  );
});

test("locales: each tenant's messages are prefixed; Userkit's keep their names", () => {
  const d = fakeDists();
  run(d);
  const en = JSON.parse(read(d, "_locales/en/messages.json"));
  assert.equal(en.extname.message, "Vitruvian Userkit");
  assert.equal(en.stylus_extname.message, "Stylus");
  assert.equal(en.vm_extname.message, "Violentmonkey");
});

test("pages: the shim comes before every script, and the page is recorded as the tenant's", () => {
  const d = fakeDists();
  run(d);
  const manage = read(d, "manage.html");
  assert.ok(
    manage.indexOf('page-shim.js" data-tenant="stylus"') <
      manage.indexOf("/js/manage.js"),
  );
  const options = read(d, "options/index.html");
  assert.ok(
    options.indexOf('data-tenant="vm"') < options.indexOf("/options/index.js"),
  );
  const config = read(d, "userkit/config.js");
  assert.match(config, /"pages":\["\/manage.html"\]/);
  assert.match(config, /"pages":\["\/options\/index.html"\]/);
});

test("service worker: each tenant runs through the host, in the order of tenants.json", () => {
  const d = fakeDists();
  run(d);
  assert.match(
    read(d, "sw.js"),
    /importScripts\("\/userkit\/config.js", "\/userkit\/tenant-chrome.js", "\/userkit\/sw-host.js", "\/userkit\/tenants\/stylus-sw.js", "\/userkit\/tenants\/vm-sw.js"\)/,
  );
});

test("service worker: a strict tenant stays strict inside the with block", () => {
  const calls = [];
  const sandbox = {
    __userkit: {
      runTenant: (id, body) => {
        const g = { marker: id };
        body.call(g, g);
      },
    },
    calls,
  };
  vm.runInNewContext(
    wrapServiceWorker(
      "t",
      '"use strict";\ncalls.push(typeof this, marker, (function () { return this; })());',
    ),
    sandbox,
  );
  assert.deepEqual(sandbox.calls, ["object", "t", undefined]);
});

test("fails closed: an upstream manifest key with no merge rule stops the build", () => {
  const d = fakeDists({ stylus: { side_panel: { default_path: "x.html" } } });
  assert.throws(() => run(d), /no merge rule for manifest key\(s\) side_panel/);
});

test("fails closed: two tenants shipping the same file stops the build", () => {
  const d = fakeDists({ clash: true });
  assert.throws(
    () => run(d),
    /js\/apply.js is shipped by both Stylus and Violentmonkey/,
  );
});

test("helpers: message references and shim injection without a <head>", () => {
  assert.equal(
    prefixMessageRefs("__MSG_reload__ and __MSG_@@ui_locale__", "vm"),
    "__MSG_vm_reload__ and __MSG_@@ui_locale__",
  );
  assert.match(
    injectShim("<title>x</title>", "vm"),
    /^<script src="\/userkit\/config.js">/,
  );
});

test("design system: Userkit's pages get tokens.css, everything it references, the mark and the font licence", () => {
  const d = fakeDists();
  run(d);
  const shipped = fs
    .readdirSync(path.join(d.out, "userkit/design-system"), { recursive: true })
    .filter((f) =>
      fs.statSync(path.join(d.out, "userkit/design-system", f)).isFile(),
    )
    .map((f) => f.split(path.sep).join("/"))
    .sort();
  assert.deepEqual(shipped, [
    "NOTICE.txt",
    "brand/medallion.png",
    "brand/vitruvian-mark.svg",
    "fonts/OFL.txt",
    "fonts/plex.woff2",
    "tokens.css",
  ]);
});

test("design system: a file tokens.css references but the design system lacks stops the build", () => {
  const d = fakeDists();
  fs.rmSync(path.join(d.designSystem, "fonts/plex.woff2"));
  assert.throws(() => run(d), /has no fonts\/plex\.woff2/);
});

test("config: each tenant's theme message reaches Userkit's pages", () => {
  const d = fakeDists();
  run(d);
  const config = read(d, "userkit/config.js");
  assert.match(config, /"uiTheme":"\$theme"/);
  assert.match(config, /"schemeSwitcher\.enabled":"\$theme"/);
});

test("config: the catalog's address and key, from tenants.json or the test flags", () => {
  const d = fakeDists();
  run(d);
  const prefix = "(globalThis.__userkit ||= {}).config = ";
  const configOf = () => {
    const text = read(d, "userkit/config.js");
    return JSON.parse(text.slice(prefix.length, text.lastIndexOf(";")));
  };
  const spec = JSON.parse(
    fs.readFileSync(new URL("../tenants.json", import.meta.url), "utf8"),
  );
  assert.deepEqual(configOf().catalog, {
    index: spec.catalog.index,
    publicKey: spec.catalog.publicKey,
  });

  const key = Buffer.alloc(32, 7).toString("base64");
  assemble({
    out: d.out,
    version: "1.2.3",
    dist: { stylus: d.stylus, vm: d.vm },
    designSystem: d.designSystem,
    catalogIndex: "http://127.0.0.1:9/index.json",
    catalogKey: key,
  });
  assert.deepEqual(configOf().catalog, {
    index: "http://127.0.0.1:9/index.json",
    publicKey: key,
  });

  const base = {
    out: d.out,
    version: "1.2.3",
    dist: { stylus: d.stylus, vm: d.vm },
    designSystem: d.designSystem,
  };
  assert.throws(
    () => assemble({ ...base, catalogIndex: "http://example.com/index.json" }),
    /must be https:\/\//,
  );
  assert.throws(
    () => assemble({ ...base, catalogKey: "c2hvcnQ=" }),
    /32 bytes/,
  );
  assert.deepEqual(
    parseArgs([
      "--out",
      "o",
      "--version",
      "1",
      "--design-system",
      "ds",
      "--catalog-index",
      "https://x/i.json",
      "--catalog-key",
      key,
    ]).catalogIndex,
    "https://x/i.json",
  );
});

test("pages: the Catalog tab and the install page ship with Userkit", () => {
  const d = fakeDists();
  run(d);
  for (const rel of [
    "catalog.html",
    "catalog.js",
    "catalog-core.js",
    "catalog.css",
    "install.html",
    "install.js",
  ]) {
    assert.ok(fs.existsSync(path.join(d.out, "userkit", rel)), rel);
  }
});

test("design-system lock: lists every shipped file and names the ones that changed", async () => {
  const { renderLock, lockDiff } =
    await import("../tools/design-system-lock.mjs");
  const d = fakeDists();
  const before = renderLock(d.designSystem);
  assert.deepEqual(
    before
      .split("\n")
      .filter((l) => l && !l.startsWith("#"))
      .map((l) => l.split(/\s+/)[1]),
    [
      "tokens.css",
      "brand/medallion.png",
      "brand/vitruvian-mark.svg",
      "fonts/OFL.txt",
      "fonts/plex.woff2",
    ],
  );
  assert.deepEqual(lockDiff(before, before), []);
  fs.writeFileSync(path.join(d.designSystem, "fonts/plex.woff2"), "new font");
  fs.writeFileSync(
    path.join(d.designSystem, "Button.tsx"),
    "not shipped either",
  );
  assert.deepEqual(lockDiff(before, renderLock(d.designSystem)), [
    "fonts/plex.woff2",
  ]);
  assert.deepEqual(
    lockDiff("", before).length,
    5,
    "a missing lock names every file",
  );
});
