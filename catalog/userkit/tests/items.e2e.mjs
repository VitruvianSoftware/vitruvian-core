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

// Runs every catalog item in headless Chrome against its own fixture pages.
//
//   bazel run //catalog/userkit:items_e2e [-- <id> ...]
//   node tests/items.e2e.mjs [<id> ...]      (CHROME_BIN names the browser)
//
// Each item gets its own local web server, so its own origin and storage. The
// server serves the item's fixture files (fixture.html at /) and any `pages`
// its test.mjs exports. Pages the test opens get the item injected before
// their own scripts (tests/harness.mjs), and fail the test if they throw.
//
// An item's test.mjs default-exports async (t) => { ... } with:
//   t.open(path, {inject = true})  a page (packages/cdp-client) with the item in it
//   t.url(path)                    the full URL of a path on the item's server
//   t.ok(value, what) / t.equal(actual, expected, what)
//   t.waitFor(fn, opts), t.sleep(ms), t.chrome (the browser)
// An item without a test.mjs is still opened on a blank page, to check it loads.
import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { kindOf } from "../tools/catalog.mjs";
import { itemInit } from "./harness.mjs";

// The CDP client: packages/cdp-client in the monorepo, vendor/cdp-client in
// the catalog-userkit mirror (Copybara copies it there).
const here = path.dirname(fileURLToPath(import.meta.url));
const cdpPath = [
  path.join(here, "../../../packages/cdp-client/src/cdp.mjs"),
  path.join(here, "../vendor/cdp-client/cdp.mjs"),
].find((p) => fs.existsSync(p));
if (!cdpPath)
  throw new Error(
    "cannot find the CDP client (packages/cdp-client or vendor/cdp-client)",
  );
const { launch, sleep, waitFor } = await import(pathToFileURL(cdpPath).href);

const root = process.env.USERKIT_CATALOG_DIR || path.resolve(here, "..");
const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".json": "application/json",
  ".txt": "text/plain; charset=utf-8",
  ".webm": "video/webm",
  ".png": "image/png",
  ".svg": "image/svg+xml",
};

function serve(dir, pages) {
  const server = http.createServer((req, res) => {
    const url = new URL(req.url, "http://x");
    const page = pages[url.pathname];
    if (page) {
      res.writeHead(200, {
        "content-type": page.type || "text/html; charset=utf-8",
      });
      return res.end(page.body);
    }
    const name = url.pathname === "/" ? "fixture.html" : url.pathname.slice(1);
    const file = path.join(dir, name);
    if (!/^fixture[\w.-]*$/.test(name) || !fs.existsSync(file)) {
      res.writeHead(404, { "content-type": "text/plain" });
      return res.end("not found");
    }
    const data = fs.readFileSync(file);
    const range = req.headers.range?.match(/bytes=(\d+)-(\d*)/);
    const type = TYPES[path.extname(file)] || "application/octet-stream";
    if (range) {
      // Media elements seek with range requests.
      const start = +range[1];
      const end = range[2] ? +range[2] : data.length - 1;
      res.writeHead(206, {
        "content-type": type,
        "content-range": `bytes ${start}-${end}/${data.length}`,
        "accept-ranges": "bytes",
        "content-length": end - start + 1,
      });
      return res.end(data.subarray(start, end + 1));
    }
    res.writeHead(200, {
      "content-type": type,
      "accept-ranges": "bytes",
      "content-length": data.length,
    });
    res.end(data);
  });
  return new Promise((resolve) =>
    server.listen(0, "127.0.0.1", () => resolve(server)),
  );
}

async function runItem(chrome, id) {
  const dir = path.join(root, "items", id);
  const file = fs.readdirSync(dir).find((f) => kindOf(f));
  const init = itemInit(file, fs.readFileSync(path.join(dir, file), "utf8"));
  const testFile = path.join(dir, "test.mjs");
  const mod = fs.existsSync(testFile)
    ? await import(pathToFileURL(testFile).href)
    : {};
  const server = await serve(dir, mod.pages || {});
  const base = `http://127.0.0.1:${server.address().port}`;
  const opened = [];
  const failures = [];
  let checks = 0;
  const t = {
    chrome,
    sleep,
    waitFor,
    url: (p) => base + p,
    async open(p, { inject = true } = {}) {
      const page = await chrome.open(base + p, { init: inject ? [init] : [] });
      await page.send("Emulation.setFocusEmulationEnabled", { enabled: true });
      opened.push(page);
      return page;
    },
    ok(value, what) {
      checks++;
      if (!value) failures.push(`${what}: got ${JSON.stringify(value)}`);
    },
    equal(actual, expected, what) {
      checks++;
      if (JSON.stringify(actual) !== JSON.stringify(expected)) {
        failures.push(
          `${what}: expected ${JSON.stringify(expected)}, got ${JSON.stringify(actual)}`,
        );
      }
    },
  };
  try {
    if (mod.default) await mod.default(t);
    else {
      const page = await t.open("/__blank", { inject: true });
      t.ok(
        await page.evaluate("document.readyState === 'complete'"),
        "the item loads on a page",
      );
    }
    await sleep(100);
    for (const page of opened) {
      for (const e of page.errors)
        failures.push(`the page threw: ${e.exception?.description || e.text}`);
    }
  } catch (err) {
    failures.push(`the test threw: ${err.stack || err}`);
  } finally {
    for (const page of opened) await page.close().catch(() => {});
    server.close();
  }
  return { checks, failures };
}

const ids = process.argv.slice(2).filter((a) => !a.startsWith("-"));
const all = fs
  .readdirSync(path.join(root, "items"))
  .filter((d) => fs.statSync(path.join(root, "items", d)).isDirectory())
  .sort();
const unknown = ids.filter((id) => !all.includes(id));
if (unknown.length) {
  console.error(`no such item: ${unknown.join(", ")}`);
  process.exit(2);
}
const chrome = await launch();
let failed = 0;
let total = 0;
const run = ids.length ? ids : all;
try {
  for (const id of run) {
    const { checks, failures } = await runItem(chrome, id);
    total += checks;
    if (failures.length) {
      failed++;
      console.log(
        `not ok ${id} (${checks} checks)\n${failures.map((f) => `    ${f}`).join("\n")}`,
      );
    } else {
      console.log(`ok ${id} (${checks} checks)`);
    }
  }
} finally {
  chrome.close();
}
console.log(
  failed
    ? `\n${failed} of ${run.length} item(s) failed`
    : `\nall ${run.length} items passed (${total} checks)`,
);
process.exit(failed ? 1 : 0);
