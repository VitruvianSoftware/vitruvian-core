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
  actionArgs,
  createPdClient,
  pdctlCandidates,
  resolvePdctl,
} from "../plugin/sidecars/panel/lib/pd_client.mjs";

const HOME = "/home/tester";

test("resolvePdctl prefers the --pdctl flag, then PDCTL_BIN", () => {
  assert.equal(
    resolvePdctl({
      argv: ["node", "main.mjs", "--pdctl", "/x/pdctl"],
      env: { PDCTL_BIN: "/y/pdctl" },
      home: HOME,
      exists: () => true,
    }),
    "/x/pdctl",
  );
  assert.equal(
    resolvePdctl({
      argv: ["node", "main.mjs", "--pdctl=/z/pdctl"],
      env: {},
      home: HOME,
      exists: () => true,
    }),
    "/z/pdctl",
  );
  assert.equal(
    resolvePdctl({
      argv: [],
      env: { PDCTL_BIN: "/y/pdctl" },
      home: HOME,
      exists: () => true,
    }),
    "/y/pdctl",
  );
});

test("resolvePdctl walks the install locations in order, then falls back to PATH", () => {
  const order = pdctlCandidates({ argv: [], env: {}, home: HOME });
  assert.deepEqual(order, [
    `${HOME}/.local/bin/pdctl`,
    "/opt/homebrew/bin/pdctl",
    "/usr/local/bin/pdctl",
    "pdctl",
  ]);
  const only = (path) => (candidate) => candidate === path;
  assert.equal(
    resolvePdctl({
      argv: [],
      env: {},
      home: HOME,
      exists: only("/opt/homebrew/bin/pdctl"),
    }),
    "/opt/homebrew/bin/pdctl",
  );
  assert.equal(
    resolvePdctl({ argv: [], env: {}, home: HOME, exists: () => true }),
    `${HOME}/.local/bin/pdctl`,
  );
  assert.equal(
    resolvePdctl({ argv: [], env: {}, home: HOME, exists: () => false }),
    "pdctl",
  );
});

test("actionArgs builds argv for each action", () => {
  assert.deepEqual(actionArgs({ action: "ack", incident_id: "Q1ABC" }), {
    action: "ack",
    args: ["--id", "Q1ABC"],
  });
  assert.deepEqual(
    actionArgs({ action: "snooze", incident_id: "Q1ABC", minutes: 60 }).args,
    ["--id", "Q1ABC", "--minutes", "60"],
  );
  assert.deepEqual(
    actionArgs({ action: "resolve", incident_id: "Q1ABC" }).args,
    ["--id", "Q1ABC", "--confirm"],
  );
  assert.deepEqual(
    actionArgs({ action: "note", incident_id: "Q1ABC", note: "  restarted  " })
      .args,
    ["--id", "Q1ABC", "--note", "restarted"],
  );
  assert.deepEqual(
    actionArgs({ action: "escalate", incident_id: "Q1ABC", level: 3 }).args,
    ["--id", "Q1ABC", "--level", "3"],
  );
  assert.deepEqual(
    actionArgs({ action: "reassign", incident_id: "Q1ABC", user_id: "P9XYZ" })
      .args,
    ["--id", "Q1ABC", "--user-id", "P9XYZ"],
  );
});

test("actionArgs refuses malformed requests", () => {
  const bad = [
    { action: "delete", incident_id: "Q1" },
    { action: "ack", incident_id: "" },
    { action: "ack", incident_id: "Q1; rm -rf /" },
    { action: "ack", incident_id: "--id" },
    { action: "snooze", incident_id: "Q1", minutes: 0 },
    { action: "snooze", incident_id: "Q1", minutes: 1.5 },
    { action: "snooze", incident_id: "Q1", minutes: 99999 },
    { action: "snooze", incident_id: "Q1" },
    { action: "note", incident_id: "Q1", note: "   " },
    { action: "note", incident_id: "Q1", note: "x".repeat(4001) },
    { action: "escalate", incident_id: "Q1", level: 0 },
    { action: "reassign", incident_id: "Q1", user_id: "bad id" },
    { action: "reassign", incident_id: "Q1" },
  ];
  for (const request of bad) {
    assert.throws(() => actionArgs(request), Error, JSON.stringify(request));
  }
});

test("actionArgs keeps a note that starts with a dash from becoming an option", () => {
  const { args } = actionArgs({
    action: "note",
    incident_id: "Q1",
    note: "--confirm now",
  });
  assert.equal(args[3].startsWith("-"), false);
  assert.match(args[3], /--confirm now/);
});

function fakeExec(handler) {
  const calls = [];
  const impl = (bin, args, options, callback) => {
    calls.push({ bin, args, options });
    handler({ bin, args, options }, callback);
  };
  return { impl, calls };
}

test("the client runs pdctl with argv arrays and no shell", async () => {
  const exec = fakeExec((_call, cb) =>
    cb(null, JSON.stringify({ ok: true }), ""),
  );
  const client = createPdClient({
    bin: "/bin/pdctl",
    execFileImpl: exec.impl,
    env: {},
  });
  await client.doctor();
  await client.snapshot();
  await client.snapshot({ refresh: true });
  await client.action({ action: "snooze", incident_id: "Q1", minutes: 15 });
  await client.audit(10);
  assert.deepEqual(
    exec.calls.map((c) => c.args),
    [
      ["doctor", "--json"],
      ["snapshot", "--json"],
      ["snapshot", "--json", "--refresh"],
      ["action", "snooze", "--id", "Q1", "--minutes", "15", "--json"],
      ["audit", "--json", "--limit", "10"],
    ],
  );
  for (const call of exec.calls) {
    assert.equal(call.bin, "/bin/pdctl");
    assert.equal(call.options.shell, undefined);
    assert.ok(call.options.timeout > 0);
  }
});

test("hostile text only ever travels as a single argv element", async () => {
  const exec = fakeExec((_call, cb) => cb(null, "{}", ""));
  const client = createPdClient({
    bin: "pdctl",
    execFileImpl: exec.impl,
    env: {},
  });
  const note = "$(touch /tmp/pwned); `id` | cat /etc/passwd";
  await client.action({ action: "note", incident_id: "Q1", note });
  const argv = exec.calls[0].args;
  assert.equal(argv.filter((a) => a === note).length, 1);
});

test("runbooks and audit accept both a bare array and a wrapped object", async () => {
  let reply = [{ id: "a" }];
  const exec = fakeExec((_call, cb) => cb(null, JSON.stringify(reply), ""));
  const client = createPdClient({
    bin: "pdctl",
    execFileImpl: exec.impl,
    env: {},
  });
  assert.deepEqual(await client.runbooks(), [{ id: "a" }]);
  reply = { runbooks: [{ id: "b" }], entries: [{ at: 1 }] };
  assert.deepEqual(await client.runbooks(), [{ id: "b" }]);
  assert.deepEqual(await client.audit(), [{ at: 1 }]);
  assert.deepEqual(exec.calls[2].args, ["audit", "--json", "--limit", "50"]);
});

test("errors carry pdctl's own message, a missing binary is explained, bad JSON is rejected", async () => {
  const failing = fakeExec((_call, cb) =>
    cb(Object.assign(new Error("exit 1"), { code: 1 }), "", "not signed in\n"),
  );
  await assert.rejects(
    createPdClient({
      bin: "pdctl",
      execFileImpl: failing.impl,
      env: {},
    }).snapshot(),
    /not signed in/,
  );
  const json = fakeExec((_call, cb) =>
    cb(
      Object.assign(new Error("exit 1"), { code: 1 }),
      JSON.stringify({ ok: false, error: "incident not found" }),
      "",
    ),
  );
  await assert.rejects(
    createPdClient({ bin: "pdctl", execFileImpl: json.impl, env: {} }).action({
      action: "ack",
      incident_id: "Q1",
    }),
    (err) => err.message === "incident not found",
  );
  const missing = fakeExec((_call, cb) =>
    cb(Object.assign(new Error("spawn"), { code: "ENOENT" }), "", ""),
  );
  await assert.rejects(
    createPdClient({
      bin: "/nope/pdctl",
      execFileImpl: missing.impl,
      env: {},
    }).doctor(),
    /pdctl not found \(\/nope\/pdctl\)/,
  );
  const junk = fakeExec((_call, cb) => cb(null, "<html>", ""));
  await assert.rejects(
    createPdClient({ bin: "pdctl", execFileImpl: junk.impl, env: {} }).doctor(),
    /did not return JSON/,
  );
});

test("invalid actions never reach pdctl", async () => {
  const exec = fakeExec((_call, cb) => cb(null, "{}", ""));
  const client = createPdClient({
    bin: "pdctl",
    execFileImpl: exec.impl,
    env: {},
  });
  assert.throws(
    () => client.action({ action: "ack", incident_id: "a b" }),
    Error,
  );
  assert.equal(exec.calls.length, 0);
});
