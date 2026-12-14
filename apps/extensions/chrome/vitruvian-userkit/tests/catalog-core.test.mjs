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

// host/catalog-core.js: signature and hash checks, caching, site matching.
import assert from "node:assert/strict";
import crypto from "node:crypto";
import path from "node:path";
import test from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
await import(pathToFileURL(path.join(here, "../host/catalog-core.js")).href);
const core = globalThis.__userkitCatalog;

const { publicKey, privateKey } = crypto.generateKeyPairSync("ed25519");
const PUB = Buffer.from(
  publicKey.export({ format: "jwk" }).x,
  "base64url",
).toString("base64");
const sign = (buf) =>
  `${crypto.sign(null, buf, privateKey).toString("base64")}\n`;

const CODE = "// ==UserScript==\n// @name A\n// ==/UserScript==\n";
const ITEM = {
  id: "a",
  kind: "script",
  name: "A",
  file: "items/a/a.user.js",
  sha256: crypto.createHash("sha256").update(CODE).digest("hex"),
  sites: [{ match: "https://example.com/*" }],
  everywhere: false,
};
const INDEX = Buffer.from(JSON.stringify({ format: 1, items: [ITEM] }));
const BASE = "https://cdn.test/userkit/catalog/";

/** A fetch that serves `files` (path under BASE -> body) and counts requests. */
function server(files) {
  const f = async (url) => {
    f.calls++;
    const rel = url.slice(BASE.length);
    if (!(rel in files)) return new Response("missing", { status: 404 });
    return new Response(files[rel]);
  };
  f.calls = 0;
  return f;
}
const memory = () => {
  const m = new Map();
  return { getItem: (k) => m.get(k) ?? null, setItem: (k, v) => m.set(k, v) };
};
const good = () =>
  server({
    "index.json": INDEX,
    "index.json.sig": sign(INDEX),
    [ITEM.file]: CODE,
  });

test("a signed index loads, and its files are checked against their sha256", async () => {
  const catalog = await core.fetchCatalog(`${BASE}index.json`, PUB, good());
  assert.equal(catalog.index.items[0].id, "a");
  const { code, url } = await core.fetchItem(catalog, ITEM, good());
  assert.equal(code, CODE);
  assert.equal(url, `${BASE}items/a/a.user.js`);
  const tampered = server({ [ITEM.file]: `${CODE}alert(1)\n` });
  await assert.rejects(
    core.fetchItem(catalog, ITEM, tampered),
    /not the file the catalog lists/,
  );
});

test("an index that is not signed with the key is refused", async () => {
  const other = crypto.generateKeyPairSync("ed25519").privateKey;
  const forged = server({
    "index.json": INDEX,
    "index.json.sig": crypto.sign(null, INDEX, other).toString("base64"),
  });
  await assert.rejects(
    core.fetchCatalog(`${BASE}index.json`, PUB, forged),
    /signature does not check out/,
  );
  const changed = Buffer.concat([INDEX, Buffer.from(" ")]);
  const edited = server({
    "index.json": changed,
    "index.json.sig": sign(INDEX),
  });
  await assert.rejects(
    core.fetchCatalog(`${BASE}index.json`, PUB, edited),
    /signature does not check out/,
  );
  const junk = server({ "index.json": INDEX, "index.json.sig": "not base64!" });
  await assert.rejects(
    core.fetchCatalog(`${BASE}index.json`, PUB, junk),
    /signature does not check out/,
  );
  await assert.rejects(
    core.fetchCatalog(`${BASE}index.json`, PUB, server({})),
    /not available right now \(HTTP 404\)/,
  );
});

test("a newer format is refused with a reason", async () => {
  const next = Buffer.from(JSON.stringify({ format: 2, items: [] }));
  await assert.rejects(
    core.fetchCatalog(
      `${BASE}index.json`,
      PUB,
      server({ "index.json": next, "index.json.sig": sign(next) }),
    ),
    /newer format/,
  );
});

test("the cache is used while fresh, re-verified, and kept when the network fails", async () => {
  const storage = memory();
  const net = good();
  const opts = { indexUrl: `${BASE}index.json`, publicKey: PUB, storage };
  await core.loadCatalog({ ...opts, fetchImpl: net });
  assert.equal(net.calls, 2);
  await core.loadCatalog({ ...opts, fetchImpl: net });
  assert.equal(net.calls, 2, "a fresh cache needs no network");
  await core.loadCatalog({ ...opts, fetchImpl: net, refresh: true });
  assert.equal(net.calls, 4, "refresh goes to the network");

  const offline = async () => {
    throw new TypeError("Failed to fetch");
  };
  const stale = await core.loadCatalog({
    ...opts,
    fetchImpl: offline,
    refresh: true,
  });
  assert.equal(stale.index.items[0].id, "a");
  assert.match(stale.stale, /Could not reach the catalog/);

  // A cache edited on disk no longer verifies, so it is not used.
  const c = JSON.parse(storage.getItem("userkit:catalog-cache"));
  storage.setItem(
    "userkit:catalog-cache",
    JSON.stringify({ ...c, text: c.text.replace('"A"', '"B"') }),
  );
  await assert.rejects(
    core.loadCatalog({ ...opts, fetchImpl: offline }),
    /Could not reach the catalog/,
  );
});

test("match patterns follow Chrome's rules", () => {
  const m = core.matchPattern;
  assert.ok(m("*://*/*", "https://a.example/x"));
  assert.ok(!m("*://*/*", "ftp://a.example/x"));
  assert.ok(m("https://*.example.com/*", "https://example.com/"));
  assert.ok(m("https://*.example.com/*", "https://a.b.example.com/p?q"));
  assert.ok(!m("https://*.example.com/*", "https://badexample.com/"));
  assert.ok(m("https://example.com/docs/*", "https://example.com/docs/a"));
  assert.ok(!m("https://example.com/docs/*", "https://example.com/blog"));
  assert.ok(m("file:///*", "file:///tmp/a.json"));
  assert.ok(m("<all_urls>", "http://localhost:8080/"));
});

test("fit: made for this site, works everywhere, or not here", () => {
  assert.equal(core.fit(ITEM, "https://example.com/x"), "site");
  assert.equal(core.fit(ITEM, "https://other.com/"), null);
  assert.equal(
    core.fit(
      { ...ITEM, everywhere: true, sites: [{ match: "*://*/*" }] },
      "https://other.com/",
    ),
    "everywhere",
  );
  assert.equal(
    core.fit(
      {
        ...ITEM,
        everywhere: true,
        sites: [{ match: "*://*/*" }, { excludeMatch: "https://bank.test/*" }],
      },
      "https://bank.test/a",
    ),
    null,
  );
  const style = {
    kind: "style",
    sites: [
      { domain: "wikipedia.org" },
      { urlPrefix: "https://x.test/a" },
      { regexp: "https://r\\.test/\\d+" },
    ],
    everywhere: false,
  };
  assert.equal(core.fit(style, "https://en.wikipedia.org/wiki/A"), "site");
  assert.equal(core.fit(style, "https://notwikipedia.org/"), null);
  assert.equal(core.fit(style, "https://x.test/abc"), "site");
  assert.equal(core.fit(style, "https://r.test/42"), "site");
  assert.equal(
    core.fit(style, "https://r.test/42/more"),
    null,
    "a regexp must match the whole address",
  );
  assert.equal(
    core.fit(
      { kind: "style", sites: [], everywhere: true },
      "https://any.test/",
    ),
    "everywhere",
  );
  assert.equal(
    core.fit(ITEM, "chrome://extensions/"),
    null,
    "browser pages fit nothing",
  );
});

test("versions compare numerically", () => {
  assert.equal(core.compareVersions("1.10.0", "1.9.0"), 1);
  assert.equal(core.compareVersions("1.0.0", "1.0.0"), 0);
  assert.equal(core.compareVersions("0.9", "1.0.0"), -1);
});

test("tenant replies are unwrapped, and their errors surface", async () => {
  const vm = (reply) => async () => reply;
  assert.equal(
    await core.askViolentmonkey("GetScriptVer", {}, vm(["1.2.0", null])),
    "1.2.0",
  );
  await assert.rejects(
    core.askViolentmonkey(
      "ConfirmInstall",
      {},
      vm([null, ["Invalid script", "stack"]]),
    ),
    /Invalid script/,
  );
  await assert.rejects(
    core.askViolentmonkey("X", {}, vm(undefined)),
    /did not answer X/,
  );
  assert.equal(
    await core
      .askStylus(
        "styles.find",
        [],
        vm({ data: { usercssData: { version: "2.0.0" } } }),
      )
      .then((d) => d.usercssData.version),
    "2.0.0",
  );
  await assert.rejects(
    core.askStylus("styles.find", [], vm({ error: { message: "nope" } })),
    /nope/,
  );

  const sent = [];
  const record = (reply) => async (m) => (sent.push(m), reply);
  assert.equal(
    await core.installedVersion(
      { kind: "script", name: "A" },
      record([null, null]),
    ),
    null,
  );
  assert.equal(
    await core.installedVersion(
      { kind: "style", name: "B" },
      record({ data: { usercssData: { version: "1.0.0" } } }),
    ),
    "1.0.0",
  );
  assert.deepEqual(sent, [
    {
      cmd: "GetScriptVer",
      data: { meta: { name: "A", namespace: core.NAMESPACE } },
    },
    {
      data: {
        method: "invokeAPI",
        path: "styles.find",
        args: [{ name: "B", namespace: core.NAMESPACE }, "usercssData"],
      },
    },
  ]);
});
