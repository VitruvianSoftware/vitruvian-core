// Generated from apps/antigravity/sidecar_runtime.mjs by //apps/antigravity:hooks-gen. Do not edit; run `bazel run //apps/antigravity:hooks-gen -- --write`.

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

// Server plumbing every Antigravity plugin's sidecar panel (sidecars/panel/
// main.mjs) shares: where the panel's files and data live, the plugin
// version, the static page assets, JSON errors, and the raw node:http helpers
// the standalone fallback server uses.
//
// Each plugin installs standalone, so //apps/antigravity:hooks-gen copies this
// file into every plugin as sidecars/panel/lib/sidecar-runtime.mjs and fails
// the build if a copy drifts. It imports only node: built-ins; sidecar_sdk's
// Response class is passed in, because Antigravity resolves that module at
// launch and tests cannot.

import { readFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";

/** Largest JSON request body readBoundedJsonBody accepts by default. */
export const MAX_JSON_BODY_BYTES = 64 * 1024;

/** Returns `(name) => text` reading `name` relative to the panel directory. */
export function localReader(here) {
  return (name) => readFileSync(join(here, name), "utf8");
}

/**
 * The plugin's version from plugin.json two levels above the panel directory,
 * or `fallback` if the file is missing, unreadable or has no version.
 */
export function readPluginVersion(here, fallback = "") {
  try {
    return String(
      JSON.parse(readFileSync(join(here, "..", "..", "plugin.json"), "utf8"))
        .version ?? fallback,
    );
  } catch {
    return fallback;
  }
}

/** Antigravity's app data folder (shared by every plugin). */
export function appDataDir(env = process.env) {
  return (
    env.ANTIGRAVITY_APP_DATA_DIR || join(homedir(), ".gemini", "antigravity")
  );
}

/** This plugin's own data folder, or `.data` inside the panel directory. */
export function executableDataDir(here, env = process.env) {
  return env.ANTIGRAVITY_EXECUTABLE_DATA_DIR || join(here, ".data");
}

/** Returns `(message, status = 400) => Response` with a `{ error }` JSON body. */
export function jsonError(Response) {
  return (message, status = 400) =>
    new Response(JSON.stringify({ error: message }), {
      contentType: "application/json",
      status,
    });
}

/** The OpenUI modules a panel serves from lib/ when `openui` is on. */
export const OPENUI_MODULES = Object.freeze([
  "openui.mjs",
  "openui-runtime.mjs",
]);

/**
 * Registers the panel's static assets on a sidecar_sdk SidecarApp:
 * `/` (index.html), `/app.js`, `/styles.css` and, unless `openui` is false,
 * the OpenUI Lang parser and renderer from lib/ (`/openui.mjs`,
 * `/openui-runtime.mjs`) for the page or anything else that wants to draw
 * the document /api/openui returns. Files are read on every request.
 */
export function servePanelAssets(
  app,
  Response,
  readLocal,
  { openui = true } = {},
) {
  app.page("/", () => readLocal("index.html"));
  app.page("/app.js", () => readLocal("app.js"));
  app.api(
    "/styles.css",
    () => new Response(readLocal("styles.css"), { contentType: "text/css" }),
    "GET",
  );
  if (!openui) return;
  for (const name of OPENUI_MODULES) {
    app.api(
      `/${name}`,
      () =>
        new Response(readLocal(join("lib", name)), {
          contentType: "text/javascript",
        }),
      "GET",
    );
  }
}

// ---------------------------------------------------------------------------
// Raw node:http helpers, for a panel that also runs its own server when
// sidecar_sdk is unavailable.

/** Writes `payload` as a JSON response unless the response is already over. */
export function sendJson(res, statusCode, payload, extraHeaders = {}) {
  if (res.writableEnded || res.destroyed) return;
  res.writeHead(statusCode, {
    "Content-Type": "application/json; charset=utf-8",
    ...extraHeaders,
  });
  res.end(JSON.stringify(payload));
}

/** Writes a 200 response with `body` as `contentType` (charset utf-8). */
export function sendText(res, contentType, body) {
  res.writeHead(200, { "Content-Type": `${contentType}; charset=utf-8` });
  res.end(body);
}

/** The HTTP status an error carries in `statusCode`, else `fallback`. */
export function errorStatus(err, fallback = 400) {
  return err && typeof err === "object" && typeof err.statusCode === "number"
    ? err.statusCode
    : fallback;
}

/** Sends `err` as a JSON `{ error }` response with its errorStatus. */
export function sendJsonError(res, err) {
  sendJson(res, errorStatus(err), {
    error: err instanceof Error ? err.message : "Invalid request",
  });
}

function httpError(statusCode, message) {
  const err = new Error(message);
  err.statusCode = statusCode;
  return err;
}

/**
 * Reads a request body of at most `maxBytes` and parses it as a JSON object.
 *
 * Rejects with an Error carrying `statusCode`: 413 when the body is too large
 * (the rest is drained, and the socket destroyed past 8x the limit), 400 for
 * invalid JSON or a non-object. An empty body resolves to `{}` only when
 * `allowEmpty` is set.
 */
export function readBoundedJsonBody(
  req,
  { maxBytes = MAX_JSON_BODY_BYTES, allowEmpty = false } = {},
) {
  return new Promise((resolvePromise, rejectPromise) => {
    const chunks = [];
    let totalBytes = 0;
    let settled = false;
    let tooLarge = false;

    const reject = (err) => {
      if (settled) return;
      settled = true;
      rejectPromise(err);
    };

    req.on("data", (chunk) => {
      const buf = Buffer.isBuffer(chunk) ? chunk : Buffer.from(chunk);
      totalBytes += buf.length;
      if (tooLarge) {
        if (totalBytes > maxBytes * 8) {
          req.destroy();
        }
        return;
      }
      if (totalBytes > maxBytes) {
        tooLarge = true;
        chunks.length = 0;
        req.resume();
        reject(
          httpError(
            413,
            `Request body exceeds ${Math.floor(maxBytes / 1024)} KiB limit`,
          ),
        );
        return;
      }
      if (!settled) {
        chunks.push(buf);
      }
    });

    req.on("end", () => {
      if (settled) return;
      const raw = Buffer.concat(chunks, totalBytes).toString("utf8").trim();
      if (!raw) {
        if (allowEmpty) {
          settled = true;
          resolvePromise({});
          return;
        }
        reject(httpError(400, "Request body must be a JSON object"));
        return;
      }
      let parsed;
      try {
        parsed = JSON.parse(raw);
      } catch {
        reject(httpError(400, "Invalid JSON body"));
        return;
      }
      if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
        reject(httpError(400, "Request body must be a JSON object"));
        return;
      }
      settled = true;
      resolvePromise(parsed);
    });

    req.on("error", reject);
  });
}

/** Writes the response head that opens a Server-Sent Events stream. */
export function openSseHead(res) {
  res.writeHead(200, {
    "Content-Type": "text/event-stream; charset=utf-8",
    "Cache-Control": "no-cache",
    Connection: "keep-alive",
  });
}

/** The comment line SSE streams send to keep idle connections open. */
export const SSE_KEEPALIVE = ": keepalive\n\n";
