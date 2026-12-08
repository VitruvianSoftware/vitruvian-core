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

import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { Response, SidecarApp } from "sidecar_sdk";

import {
  createTeslaClient,
  resolveTeslactl,
  validateCommand,
} from "./lib/tesla_client.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const app = new SidecarApp();
const client = createTeslaClient({ bin: resolveTeslactl() });

const readLocal = (name) => readFileSync(join(HERE, name), "utf8");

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

app.page("/", () => readLocal("index.html"));
app.page("/app.js", () => readLocal("app.js"));
app.api(
  "/styles.css",
  () => new Response(readLocal("styles.css"), { contentType: "text/css" }),
  "GET",
);

app.api(
  "/api/setup",
  async () => {
    try {
      const setup = await client.callTool("get_setup_status", {});
      return { version: VERSION, setup };
    } catch (err) {
      return fail(err.message, 500);
    }
  },
  "GET",
);

app.api(
  "/api/status",
  async (_data, req) => {
    try {
      const url = new URL(
        req?.url || "http://localhost/api/status",
        "http://localhost",
      );
      const wake = url.searchParams.get("wake") === "true";
      const vin = url.searchParams.get("vin") || "";
      const setup = await client.callTool("get_setup_status", {});
      if (!setup.configured || !setup.logged_in || !setup.key_created) {
        return { version: VERSION, setup, status: null };
      }
      const args = { wake };
      if (vin) args.vin = vin;
      const status = await client.callTool("get_vehicle_status", args);
      return { version: VERSION, setup, status };
    } catch (err) {
      console.error("tesla sidecar /api/status:", err.message);
      return fail(err.message, 400);
    }
  },
  "GET",
);

app.api("/api/command", async (data) => {
  const tool = String(data?.tool ?? "").trim();
  const args =
    data?.args && typeof data.args === "object" ? { ...data.args } : {};
  const confirmed = Boolean(data?.confirmed);
  if (data?.vin && !args.vin) {
    args.vin = String(data.vin);
  }
  try {
    validateCommand(tool, args, confirmed);
  } catch (err) {
    return fail(err.message, 400);
  }
  try {
    const result = await client.callTool(tool, args);
    let status = null;
    if (tool !== "get_setup_status" && tool !== "list_vehicles") {
      try {
        status = await client.callTool("get_vehicle_status", {
          wake: false,
          ...(args.vin ? { vin: args.vin } : {}),
        });
      } catch {
        status = null;
      }
    }
    return { ok: true, result, status };
  } catch (err) {
    return fail(err.message, 400);
  }
});

app.run();
