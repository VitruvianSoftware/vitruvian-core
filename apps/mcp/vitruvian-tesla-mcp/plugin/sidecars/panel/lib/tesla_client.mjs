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

import { execFile } from "node:child_process";
import { existsSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { promisify } from "node:util";

const execFileAsync = promisify(execFile);

export const ALLOWED_TOOLS = new Set([
  "get_setup_status",
  "list_vehicles",
  "get_vehicle_status",
  "lock_doors",
  "unlock_doors",
  "start_climate",
  "stop_climate",
  "set_cabin_temperature",
  "start_charging",
  "stop_charging",
  "set_charge_limit",
  "set_charging_amps",
  "open_charge_port",
  "close_charge_port",
  "honk_horn",
  "flash_lights",
  "open_trunk",
  "close_trunk",
  "open_frunk",
  "vent_windows",
  "close_windows",
  "set_sentry_mode",
  "send_navigation",
]);

const ALWAYS_SENSITIVE_TOOLS = new Set([
  "unlock_doors",
  "open_trunk",
  "open_frunk",
  "vent_windows",
  "open_charge_port",
]);

export function isSensitiveCommand(tool, args = {}) {
  if (ALWAYS_SENSITIVE_TOOLS.has(tool)) {
    return true;
  }
  if (tool === "set_sentry_mode" && args && args.enabled === false) {
    return true;
  }
  return false;
}

export function validateCommand(tool, args = {}, confirmed = false) {
  if (typeof tool !== "string" || !ALLOWED_TOOLS.has(tool)) {
    throw new Error(`Unknown Tesla tool: ${String(tool)}`);
  }
  if (
    args !== null &&
    args !== undefined &&
    (typeof args !== "object" || Array.isArray(args))
  ) {
    throw new Error("Command arguments must be an object");
  }
  if (isSensitiveCommand(tool, args || {}) && confirmed !== true) {
    throw new Error(`${tool} requires explicit confirmation before running`);
  }
}

export function resolveTeslactl(
  argv = process.argv,
  env = process.env,
  existsFn = existsSync,
  home = homedir(),
) {
  for (let i = 0; i < argv.length; i += 1) {
    if (argv[i] === "--teslactl" && argv[i + 1]) {
      return argv[i + 1];
    }
    if (argv[i]?.startsWith("--teslactl=")) {
      return argv[i].slice("--teslactl=".length);
    }
  }
  if (env?.TESLACTL_BIN) {
    return env.TESLACTL_BIN;
  }
  const candidates = [
    join(home, ".local", "bin", "teslactl"),
    "/opt/homebrew/bin/teslactl",
    "/usr/local/bin/teslactl",
  ];
  for (const candidate of candidates) {
    if (existsFn(candidate)) {
      return candidate;
    }
  }
  return "teslactl";
}

export function createTeslaClient({
  bin = resolveTeslactl(),
  execFileFn = execFileAsync,
} = {}) {
  async function callTool(tool, args = {}) {
    if (typeof tool !== "string" || !ALLOWED_TOOLS.has(tool)) {
      throw new Error(`Unknown Tesla tool: ${String(tool)}`);
    }
    const payload = JSON.stringify(
      args && typeof args === "object" ? args : {},
    );
    try {
      const { stdout } = await execFileFn(bin, ["call", tool, payload], {
        timeout: 95_000,
        maxBuffer: 2 * 1024 * 1024,
      });
      const text = String(stdout ?? "").trim();
      return text ? JSON.parse(text) : {};
    } catch (err) {
      const stderr = String(err?.stderr ?? "").trim();
      const message =
        stderr.replace(/^teslactl:\s*/, "") ||
        err?.message ||
        "teslactl failed";
      throw new Error(message);
    }
  }

  return { bin, callTool };
}
