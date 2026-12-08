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

/* global process */

// Runs `pdctl`, the PagerDuty command line the plugin ships with. Every call
// goes through execFile with an argv array: nothing is ever handed to a shell,
// so incident text, notes and IDs cannot inject commands.

import { execFile } from "node:child_process";
import { existsSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";

export const ACTIONS = Object.freeze([
  "ack",
  "resolve",
  "snooze",
  "note",
  "escalate",
  "reassign",
]);

const DEFAULT_TIMEOUT_MS = 60_000;
const MAX_BUFFER = 8 * 1024 * 1024;
const MAX_NOTE_CHARS = 4000;
// PagerDuty object IDs are short upper-case alphanumerics.
const ID_RE = /^[A-Za-z0-9]{1,32}$/;

// Where an install puts pdctl, in the order they are tried.
export function installLocations(home = homedir()) {
  return [
    join(home, ".local", "bin", "pdctl"),
    "/opt/homebrew/bin/pdctl",
    "/usr/local/bin/pdctl",
  ];
}

// Every place pdctl may live, in priority order. The explicit flag and
// PDCTL_BIN win outright; the install locations only count when the file
// exists; the bare name is the last resort and lets PATH decide.
export function pdctlCandidates({
  argv = process.argv,
  env = process.env,
  home = homedir(),
} = {}) {
  return [
    flagValue(argv, "--pdctl"),
    env.PDCTL_BIN,
    ...installLocations(home),
    "pdctl",
  ].filter(Boolean);
}

function flagValue(argv, name) {
  for (let i = 0; i < argv.length; i += 1) {
    const arg = String(argv[i]);
    if (arg === name) return argv[i + 1] ? String(argv[i + 1]) : undefined;
    if (arg.startsWith(`${name}=`)) return arg.slice(name.length + 1);
  }
  return undefined;
}

export function resolvePdctl({
  argv = process.argv,
  env = process.env,
  home = homedir(),
  exists = existsSync,
} = {}) {
  const flag = flagValue(argv, "--pdctl");
  if (flag) return flag;
  if (env.PDCTL_BIN) return env.PDCTL_BIN;
  for (const candidate of installLocations(home)) {
    if (exists(candidate)) return candidate;
  }
  return "pdctl";
}

// Checks one action request and returns the argv tail for it (everything after
// `pdctl action <action>`). Throws a readable error for anything malformed.
export function actionArgs(request) {
  const action = String(request?.action ?? "");
  if (!ACTIONS.includes(action)) throw new Error(`Unknown action: ${action}`);
  const id = String(request?.incident_id ?? "");
  if (!ID_RE.test(id)) throw new Error("A valid incident ID is required");
  const args = ["--id", id];

  if (action === "snooze") {
    const minutes = Number(request.minutes);
    if (!Number.isInteger(minutes) || minutes < 1 || minutes > 10080) {
      throw new Error("Snooze needs a whole number of minutes (1 to 10080)");
    }
    args.push("--minutes", String(minutes));
  }
  if (action === "resolve") {
    // The panel asks twice before it gets here.
    args.push("--confirm");
  }
  if (action === "note") {
    let note = String(request.note ?? "").trim();
    if (!note) throw new Error("A note cannot be empty");
    if (note.length > MAX_NOTE_CHARS) {
      throw new Error(`A note can be at most ${MAX_NOTE_CHARS} characters`);
    }
    // A leading dash would be read as another option.
    if (note.startsWith("-")) note = `Note: ${note}`;
    args.push("--note", note);
  }
  if (action === "escalate") {
    const level = Number(request.level ?? 2);
    if (!Number.isInteger(level) || level < 1 || level > 50) {
      throw new Error("Escalation level must be a whole number from 1 to 50");
    }
    args.push("--level", String(level));
  }
  if (action === "reassign") {
    const user = String(request.user_id ?? "");
    if (!ID_RE.test(user)) throw new Error("A valid user ID is required");
    args.push("--user-id", user);
  }
  return { action, args };
}

// pdctl prints {ok:false,error} on stdout when an action fails: show the
// message, not the whole object.
function errorFromJson(stdout) {
  const text = String(stdout ?? "").trim();
  if (!text) return "";
  try {
    const parsed = JSON.parse(text);
    if (parsed && typeof parsed.error === "string") return parsed.error;
  } catch {
    // Not JSON: fall through to the raw text.
  }
  return text;
}

function runFile(execFileImpl, bin, args, { timeoutMs, env }) {
  return new Promise((resolve, reject) => {
    execFileImpl(
      bin,
      args,
      { timeout: timeoutMs, maxBuffer: MAX_BUFFER, env, windowsHide: true },
      (err, stdout, stderr) => {
        if (err) {
          const detail =
            String(stderr || "").trim() || errorFromJson(stdout) || "";
          const missing = err.code === "ENOENT";
          const message = missing
            ? `pdctl not found (${bin}). Install it with the plugin's install step or set PDCTL_BIN.`
            : detail || err.message;
          reject(Object.assign(new Error(message), { code: err.code }));
          return;
        }
        resolve(String(stdout ?? ""));
      },
    );
  });
}

function parseJson(text, what) {
  try {
    return JSON.parse(text);
  } catch {
    throw new Error(`pdctl ${what} did not return JSON`);
  }
}

export function createPdClient({
  bin = resolvePdctl(),
  execFileImpl = execFile,
  timeoutMs = DEFAULT_TIMEOUT_MS,
  env = process.env,
} = {}) {
  const run = async (args, what) =>
    parseJson(await runFile(execFileImpl, bin, args, { timeoutMs, env }), what);

  return {
    bin,
    doctor: () => run(["doctor", "--json"], "doctor"),
    snapshot: ({ refresh = false } = {}) =>
      run(
        ["snapshot", "--json", ...(refresh ? ["--refresh"] : [])],
        "snapshot",
      ),
    action: (request) => {
      const { action, args } = actionArgs(request);
      return run(["action", action, ...args, "--json"], `action ${action}`);
    },
    async runbooks() {
      const out = await run(["runbooks", "list", "--json"], "runbooks list");
      return Array.isArray(out) ? out : (out.runbooks ?? []);
    },
    async audit(limit = 50) {
      const n = Math.min(500, Math.max(1, Math.trunc(Number(limit)) || 50));
      const out = await run(["audit", "--json", "--limit", String(n)], "audit");
      return Array.isArray(out) ? out : (out.entries ?? []);
    },
  };
}
