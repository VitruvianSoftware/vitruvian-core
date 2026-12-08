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

/* global console, process */

// Backend for the PagerDuty panel. Antigravity starts this file with Node.js
// (see sidecar.json) and keeps it running while the plugin is enabled, so the
// watcher polls whether or not the panel is open. 'sidecar_sdk' is resolved
// by Antigravity; there is nothing to install.
//
// The same index.html, app.js and styles.css are served by `pdctl dashboard`.
// This file answers the same /api paths, and /api/setup adds
// capabilities.watcher = true so the page shows the agent controls.

import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { Response, SidecarApp } from "sidecar_sdk";

import { createPdClient, resolvePdctl } from "./lib/pd_client.mjs";
import { Store } from "./lib/store.mjs";
import { Watcher } from "./lib/watcher.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const DATA_DIR =
  process.env.ANTIGRAVITY_EXECUTABLE_DATA_DIR || join(HERE, ".data");

const app = new SidecarApp();
const client = createPdClient({ bin: resolvePdctl() });
const store = new Store(join(DATA_DIR, "watcher.json"));
const watcher = new Watcher({
  store,
  fetchSnapshot: (opts) => client.snapshot(opts),
  sendMessage: async (conversationId, message, opts) =>
    app.sendMessage(conversationId, message, opts),
});

const readLocal = (name) => readFileSync(join(HERE, name), "utf8");

// The plugin's version, shown in the panel so a bug report can name it.
function readVersion() {
  try {
    return String(
      JSON.parse(readFileSync(join(HERE, "..", "..", "plugin.json"), "utf8"))
        .version ?? "",
    );
  } catch {
    return "";
  }
}
const VERSION = readVersion();

const fail = (message, status = 400) =>
  new Response(JSON.stringify({ error: message }), {
    contentType: "application/json",
    status,
  });

const queryOf = (req, fallback) =>
  new URL(req?.url || fallback, "http://localhost").searchParams;

app.page("/", () => readLocal("index.html"));
app.page("/app.js", () => readLocal("app.js"));
app.api(
  "/styles.css",
  () => new Response(readLocal("styles.css"), { contentType: "text/css" }),
  "GET",
);

// What the panel shows of the watcher.
const watcherState = () => ({
  settings: store.settings(),
  pace: watcher.status(),
});

// GET /api/setup: `pdctl doctor --json` plus the version and capabilities.
app.api(
  "/api/setup",
  async () => {
    let doctor = {};
    try {
      doctor = await client.doctor();
    } catch (err) {
      return {
        version: VERSION,
        configured: false,
        authenticated: false,
        error: err.message,
        capabilities: { watcher: true, send_message: true },
      };
    }
    return {
      ...doctor,
      version: VERSION,
      capabilities: {
        ...(doctor.capabilities ?? {}),
        watcher: true,
        send_message: true,
      },
    };
  },
  "GET",
);

// GET /api/snapshot[?refresh=1]
app.api(
  "/api/snapshot",
  async (_data, req) => {
    try {
      const refresh =
        queryOf(req, "http://localhost/api/snapshot").get("refresh") === "1";
      return await client.snapshot({ refresh });
    } catch (err) {
      console.error("pagerduty sidecar /api/snapshot:", err.message);
      return fail(err.message, 502);
    }
  },
  "GET",
);

// POST /api/action {action, incident_id, minutes?, note?, level?, user_id?}
app.api("/api/action", async (data) => {
  try {
    return await client.action(data ?? {});
  } catch (err) {
    return fail(err.message);
  }
});

app.api(
  "/api/runbooks",
  async () => {
    try {
      return { runbooks: await client.runbooks() };
    } catch (err) {
      return fail(err.message, 502);
    }
  },
  "GET",
);

app.api(
  "/api/audit",
  async (_data, req) => {
    try {
      const limit =
        queryOf(req, "http://localhost/api/audit").get("limit") ?? "50";
      return { entries: await client.audit(limit) };
    } catch (err) {
      return fail(err.message, 502);
    }
  },
  "GET",
);

// GET /api/settings: what pdctl reports. (The sidecar SDK binds one method
// per path, so the watcher's own settings are written to /api/watcher-settings.)
app.api(
  "/api/settings",
  async () => {
    try {
      const doctor = await client.doctor();
      return {
        poll_seconds: doctor.poll_seconds,
        runbook_dirs: doctor.runbook_dirs,
        region: doctor.region,
        autonomy_default: doctor.autonomy_default,
      };
    } catch (err) {
      return fail(err.message, 502);
    }
  },
  "GET",
);

// POST /api/watcher-settings {autonomy?, fast_seconds?, slow_seconds?,
// auto_wake?}: answers with the watcher's state as stored.
app.api("/api/watcher-settings", (data) => {
  const { autonomy, fast_seconds, slow_seconds, auto_wake } = data ?? {};
  store.updateSettings({ autonomy, fast_seconds, slow_seconds, auto_wake });
  return watcherState();
});

app.api("/api/watcher", () => watcherState(), "GET");

// POST /api/bind {conversation_id}: the conversation to wake; null unbinds.
app.api("/api/bind", (data) => {
  const id = data?.conversation_id ?? null;
  store.updateSettings({
    conversation_id: id,
    workspace_uri: id ? (data?.workspace_uri ?? null) : null,
  });
  return watcherState();
});

// POST /api/presence {visible}: the panel reports whether it is showing.
app.api("/api/presence", async (data) => {
  await watcher.notePresence(data?.visible === true);
  return { pace: watcher.status() };
});

// POST /api/wake-now {incident_id?}: sends open incidents to the bound
// conversation right away.
app.api("/api/wake-now", async (data) => {
  try {
    const incidentId = data?.incident_id ? String(data.incident_id) : null;
    return await watcher.wakeNow({ incidentId });
  } catch (err) {
    return fail(err.message);
  }
});

watcher.start();
app.run();
