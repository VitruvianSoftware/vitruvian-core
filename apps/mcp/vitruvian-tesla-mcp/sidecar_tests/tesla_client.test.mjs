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

import assert from "node:assert/strict";
import test from "node:test";

import {
  createTeslaClient,
  isSensitiveCommand,
  resolveTeslactl,
  validateCommand,
} from "../plugin/sidecars/panel/lib/tesla_client.mjs";

test("isSensitiveCommand flags security-sensitive actions and sentry off", () => {
  for (const tool of [
    "unlock_doors",
    "open_trunk",
    "open_frunk",
    "vent_windows",
    "open_charge_port",
  ]) {
    assert.equal(isSensitiveCommand(tool, {}), true);
  }
  assert.equal(isSensitiveCommand("set_sentry_mode", { enabled: false }), true);
  assert.equal(isSensitiveCommand("set_sentry_mode", { enabled: true }), false);
  assert.equal(isSensitiveCommand("lock_doors", {}), false);
  assert.equal(isSensitiveCommand("start_climate", {}), false);
});

test("validateCommand rejects unknown tools and unconfirmed sensitive actions", () => {
  assert.throws(() => validateCommand("rm_rf", {}, true), /Unknown Tesla tool/);
  assert.throws(
    () => validateCommand("unlock_doors", {}, false),
    /confirmation/,
  );
  assert.throws(
    () => validateCommand("set_sentry_mode", { enabled: false }, false),
    /confirmation/,
  );
  assert.doesNotThrow(() => validateCommand("unlock_doors", {}, true));
  assert.doesNotThrow(() =>
    validateCommand("set_sentry_mode", { enabled: true }, false),
  );
});

test("resolveTeslactl prefers --teslactl arg, then env, then standard locations", () => {
  assert.equal(
    resolveTeslactl(
      ["node", "main.mjs", "--teslactl", "/custom/teslactl"],
      {},
      () => false,
      "/h",
    ),
    "/custom/teslactl",
  );
  assert.equal(
    resolveTeslactl(
      ["node", "main.mjs", "--teslactl=/eq/teslactl"],
      {},
      () => false,
      "/h",
    ),
    "/eq/teslactl",
  );
  assert.equal(
    resolveTeslactl(
      ["node", "main.mjs"],
      { TESLACTL_BIN: "/env/teslactl" },
      () => false,
      "/h",
    ),
    "/env/teslactl",
  );
  assert.equal(
    resolveTeslactl(
      ["node", "main.mjs"],
      {},
      (p) => p === "/h/.local/bin/teslactl",
      "/h",
    ),
    "/h/.local/bin/teslactl",
  );
});

test("createTeslaClient invokes teslactl call and surfaces stderr errors", async () => {
  let seen = null;
  const client = createTeslaClient({
    bin: "/opt/bin/teslactl",
    execFileFn: async (bin, args) => {
      seen = { bin, args };
      return {
        stdout: '{"vin":"5YJ","done":true,"message":"Doors locked."}\n',
      };
    },
  });
  const res = await client.callTool("lock_doors", { vin: "5YJ" });
  assert.equal(seen.bin, "/opt/bin/teslactl");
  assert.deepEqual(seen.args, ["call", "lock_doors", '{"vin":"5YJ"}']);
  assert.equal(res.done, true);

  const failing = createTeslaClient({
    bin: "/opt/bin/teslactl",
    execFileFn: async () => {
      const err = new Error("exit 1");
      err.stderr = "teslactl: not logged in";
      throw err;
    },
  });
  await assert.rejects(
    () => failing.callTool("lock_doors", {}),
    /not logged in/,
  );
});
