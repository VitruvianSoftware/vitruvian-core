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

// Unit tests for apps/antigravity/sidecar_runtime.mjs, the canonical source of
// every plugin's sidecars/panel/lib/sidecar-runtime.mjs.

import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer, request } from "node:http";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";
import { after, test } from "node:test";

import {
  MAX_JSON_BODY_BYTES,
  OPENUI_MODULES,
  SSE_KEEPALIVE,
  appDataDir,
  errorStatus,
  executableDataDir,
  jsonError,
  localReader,
  openSseHead,
  readBoundedJsonBody,
  readPluginVersion,
  sendJson,
  sendJsonError,
  sendText,
  servePanelAssets,
} from "./sidecar_runtime.mjs";

const TMP = mkdtempSync(join(tmpdir(), "sidecar-runtime-test-"));
after(() => rmSync(TMP, { recursive: true, force: true }));

// A plugin tree: <plugin>/plugin.json and <plugin>/sidecars/panel/{files}.
function makePlugin(name, pluginJson) {
  const plugin = join(TMP, name);
  const panel = join(plugin, "sidecars", "panel");
  mkdirSync(join(panel, "lib"), { recursive: true });
  if (pluginJson !== undefined) {
    writeFileSync(join(plugin, "plugin.json"), pluginJson);
  }
  writeFileSync(join(panel, "index.html"), "<p>index</p>");
  writeFileSync(join(panel, "app.js"), "console.log('app');");
  writeFileSync(join(panel, "styles.css"), "p{}");
  writeFileSync(join(panel, "lib", "openui.mjs"), "export const a = 1;");
  writeFileSync(
    join(panel, "lib", "openui-runtime.mjs"),
    "export const b = 2;",
  );
  return panel;
}

test("localReader reads files relative to the panel directory", () => {
  const panel = makePlugin("reader", "{}");
  const readLocal = localReader(panel);
  assert.equal(readLocal("index.html"), "<p>index</p>");
  assert.equal(readLocal(join("lib", "openui.mjs")), "export const a = 1;");
  assert.throws(() => readLocal("missing.txt"), /ENOENT/);
});

test("readPluginVersion reads plugin.json two levels up, else the fallback", () => {
  assert.equal(
    readPluginVersion(makePlugin("v-ok", '{"version":"1.2.3"}')),
    "1.2.3",
  );
  assert.equal(readPluginVersion(makePlugin("v-num", '{"version":7}')), "7");
  assert.equal(readPluginVersion(makePlugin("v-none", "{}")), "");
  assert.equal(
    readPluginVersion(makePlugin("v-none2", "{}"), "0.2.0"),
    "0.2.0",
  );
  assert.equal(readPluginVersion(makePlugin("v-bad", "not json"), "x"), "x");
  assert.equal(readPluginVersion(makePlugin("v-missing", undefined)), "");
  assert.equal(
    readPluginVersion(makePlugin("v-missing2", undefined), "0.2.0"),
    "0.2.0",
  );
});

test("appDataDir and executableDataDir honour the env, else defaults", () => {
  assert.equal(appDataDir({ ANTIGRAVITY_APP_DATA_DIR: "/a" }), "/a");
  assert.equal(appDataDir({}), join(homedir(), ".gemini", "antigravity"));
  assert.equal(
    appDataDir({ ANTIGRAVITY_APP_DATA_DIR: "" }),
    join(homedir(), ".gemini", "antigravity"),
  );
  assert.equal(
    executableDataDir("/panel", { ANTIGRAVITY_EXECUTABLE_DATA_DIR: "/d" }),
    "/d",
  );
  assert.equal(executableDataDir("/panel", {}), join("/panel", ".data"));
});

// Stands in for sidecar_sdk's Response.
class FakeResponse {
  constructor(body, opts = {}) {
    this.body = body;
    this.opts = opts;
  }
}

test("jsonError builds a JSON { error } Response, default status 400", () => {
  const fail = jsonError(FakeResponse);
  const r = fail("nope");
  assert.ok(r instanceof FakeResponse);
  assert.deepEqual(JSON.parse(r.body), { error: "nope" });
  assert.deepEqual(r.opts, { contentType: "application/json", status: 400 });
  assert.equal(fail("gone", 404).opts.status, 404);
});

function fakeApp() {
  const routes = [];
  return {
    routes,
    page: (path, handler) => routes.push({ kind: "page", path, handler }),
    api: (path, handler, method) =>
      routes.push({ kind: "api", path, handler, method }),
  };
}

test("servePanelAssets registers the page, script, styles and OpenUI modules", () => {
  const panel = makePlugin("assets", "{}");
  const app = fakeApp();
  servePanelAssets(app, FakeResponse, localReader(panel));
  assert.deepEqual(
    app.routes.map((r) => [r.kind, r.path, r.method]),
    [
      ["page", "/", undefined],
      ["page", "/app.js", undefined],
      ["api", "/styles.css", "GET"],
      ["api", "/openui.mjs", "GET"],
      ["api", "/openui-runtime.mjs", "GET"],
    ],
  );
  const byPath = Object.fromEntries(app.routes.map((r) => [r.path, r]));
  assert.equal(byPath["/"].handler(), "<p>index</p>");
  assert.equal(byPath["/app.js"].handler(), "console.log('app');");
  const css = byPath["/styles.css"].handler();
  assert.equal(css.body, "p{}");
  assert.deepEqual(css.opts, { contentType: "text/css" });
  const openui = byPath["/openui.mjs"].handler();
  assert.equal(openui.body, "export const a = 1;");
  assert.deepEqual(openui.opts, { contentType: "text/javascript" });
  assert.equal(
    byPath["/openui-runtime.mjs"].handler().body,
    "export const b = 2;",
  );
  assert.deepEqual(OPENUI_MODULES, ["openui.mjs", "openui-runtime.mjs"]);
});

test("servePanelAssets reads files per request, so edits show without restart", () => {
  const panel = makePlugin("live", "{}");
  const app = fakeApp();
  servePanelAssets(app, FakeResponse, localReader(panel));
  writeFileSync(join(panel, "index.html"), "<p>changed</p>");
  assert.equal(app.routes[0].handler(), "<p>changed</p>");
});

test("servePanelAssets with openui:false skips the OpenUI modules", () => {
  const app = fakeApp();
  servePanelAssets(app, FakeResponse, () => "", { openui: false });
  assert.deepEqual(
    app.routes.map((r) => r.path),
    ["/", "/app.js", "/styles.css"],
  );
});

test("errorStatus uses a numeric statusCode, else the fallback", () => {
  assert.equal(
    errorStatus(Object.assign(new Error("x"), { statusCode: 413 })),
    413,
  );
  assert.equal(errorStatus(new Error("x")), 400);
  assert.equal(errorStatus({ statusCode: "500" }), 400);
  assert.equal(errorStatus(null, 500), 500);
  assert.equal(errorStatus("boom"), 400);
});

// Runs `handler(req, res)` behind a real node:http server and returns
// { status, headers, body } for one request.
async function roundTrip(handler, { method = "GET", body, raw } = {}) {
  const server = createServer(handler);
  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  const { port } = server.address();
  try {
    return await new Promise((resolve, reject) => {
      const req = request(
        { host: "127.0.0.1", port, method, path: "/" },
        (res) => {
          const chunks = [];
          res.on("data", (c) => chunks.push(c));
          res.on("end", () =>
            resolve({
              status: res.statusCode,
              headers: res.headers,
              body: Buffer.concat(chunks).toString("utf8"),
            }),
          );
          res.on("error", reject);
        },
      );
      req.on("error", reject);
      if (raw) raw(req);
      else req.end(body);
    });
  } finally {
    server.closeAllConnections?.();
    await new Promise((r) => server.close(r));
  }
}

test("sendJson writes JSON with extra headers, and is a no-op once ended", async () => {
  const res = await roundTrip((_req, res) => {
    sendJson(res, 201, { ok: true }, { "X-Extra": "1" });
    sendJson(res, 500, { ignored: true });
  });
  assert.equal(res.status, 201);
  assert.equal(res.headers["content-type"], "application/json; charset=utf-8");
  assert.equal(res.headers["x-extra"], "1");
  assert.deepEqual(JSON.parse(res.body), { ok: true });
});

test("sendText writes a 200 with a utf-8 content type", async () => {
  const res = await roundTrip((_req, res) => sendText(res, "text/css", "p{}"));
  assert.equal(res.status, 200);
  assert.equal(res.headers["content-type"], "text/css; charset=utf-8");
  assert.equal(res.body, "p{}");
});

test("sendJsonError maps an error to its status and message", async () => {
  const res = await roundTrip((_req, res) =>
    sendJsonError(
      res,
      Object.assign(new Error("too big"), { statusCode: 413 }),
    ),
  );
  assert.equal(res.status, 413);
  assert.deepEqual(JSON.parse(res.body), { error: "too big" });
  const res2 = await roundTrip((_req, res) => sendJsonError(res, "weird"));
  assert.equal(res2.status, 400);
  assert.deepEqual(JSON.parse(res2.body), { error: "Invalid request" });
});

// Echoes readBoundedJsonBody's result (or error) as JSON.
const echoBody = (opts) => (req, res) =>
  readBoundedJsonBody(req, opts)
    .then((body) => sendJson(res, 200, { body }))
    .catch((err) => sendJsonError(res, err));

test("readBoundedJsonBody parses a JSON object", async () => {
  const res = await roundTrip(echoBody(), {
    method: "POST",
    body: ' {"a":1,"b":[2]} ',
  });
  assert.equal(res.status, 200);
  assert.deepEqual(JSON.parse(res.body), { body: { a: 1, b: [2] } });
});

test("readBoundedJsonBody rejects empty bodies unless allowEmpty", async () => {
  const strict = await roundTrip(echoBody(), { method: "POST", body: "  " });
  assert.equal(strict.status, 400);
  assert.deepEqual(JSON.parse(strict.body), {
    error: "Request body must be a JSON object",
  });
  const lenient = await roundTrip(echoBody({ allowEmpty: true }), {
    method: "POST",
  });
  assert.equal(lenient.status, 200);
  assert.deepEqual(JSON.parse(lenient.body), { body: {} });
});

test("readBoundedJsonBody rejects invalid JSON and non-objects with 400", async () => {
  for (const [body, error] of [
    ["{nope", "Invalid JSON body"],
    ["[1,2]", "Request body must be a JSON object"],
    ["null", "Request body must be a JSON object"],
    ['"s"', "Request body must be a JSON object"],
  ]) {
    const res = await roundTrip(echoBody(), { method: "POST", body });
    assert.equal(res.status, 400, body);
    assert.deepEqual(JSON.parse(res.body), { error }, body);
  }
});

test("readBoundedJsonBody rejects an oversize body with 413", async () => {
  const big = JSON.stringify({ pad: "x".repeat(MAX_JSON_BODY_BYTES) });
  const res = await roundTrip(echoBody(), { method: "POST", body: big });
  assert.equal(res.status, 413);
  assert.deepEqual(JSON.parse(res.body), {
    error: "Request body exceeds 64 KiB limit",
  });
  const small = await roundTrip(echoBody({ maxBytes: 2048 }), {
    method: "POST",
    body: JSON.stringify({ pad: "y".repeat(4096) }),
  });
  assert.equal(small.status, 413);
  assert.deepEqual(JSON.parse(small.body), {
    error: "Request body exceeds 2 KiB limit",
  });
});

test("openSseHead opens an event stream and SSE_KEEPALIVE is a comment", async () => {
  const res = await roundTrip((_req, res) => {
    openSseHead(res);
    res.write(SSE_KEEPALIVE);
    res.end();
  });
  assert.equal(res.status, 200);
  assert.equal(res.headers["content-type"], "text/event-stream; charset=utf-8");
  assert.equal(res.headers["cache-control"], "no-cache");
  assert.equal(res.headers.connection, "keep-alive");
  assert.equal(res.body, ": keepalive\n\n");
  assert.ok(SSE_KEEPALIVE.startsWith(":"));
});
