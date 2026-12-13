// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

// A small Chrome DevTools Protocol client for tests/e2e.mjs: start Chrome, load
// an unpacked extension, open pages, evaluate in pages and the service worker.
// Uses only Node's built-in fetch and WebSocket (Node 22+).
import { spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** Polls `fn` until it returns something truthy (or `timeout` ms pass), and returns it. */
export async function waitFor(fn, { timeout = 15000, every = 250 } = {}) {
  const end = Date.now() + timeout;
  let last;
  while (Date.now() < end) {
    try {
      if ((last = await fn())) return last;
    } catch (err) {
      last = err;
    }
    await sleep(every);
  }
  if (last instanceof Error) throw last;
  return last;
}

export async function launch({
  extension,
  chrome = process.env.CHROME_BIN || "google-chrome",
  args = [],
}) {
  const profile = fs.mkdtempSync(path.join(os.tmpdir(), "userkit-chrome-"));
  // Port 0: Chrome picks a free port and writes it to DevToolsActivePort in this
  // run's own profile, so a test can never attach to some other Chrome that
  // happens to hold a fixed port (for example one left by an earlier run).
  // detached: its own process group, so close() also ends the real browser when
  // `chrome` is a wrapper script (google-chrome is one).
  const proc = spawn(
    chrome,
    [
      "--headless=new",
      `--user-data-dir=${profile}`,
      "--remote-debugging-port=0",
      // Chrome 137+ ignores --load-extension; Extensions.loadUnpacked below needs this flag.
      "--enable-unsafe-extension-debugging",
      "--no-first-run",
      "--no-default-browser-check",
      "--no-sandbox",
      ...args,
      "about:blank",
    ],
    { stdio: "ignore", detached: true },
  );
  const stop = () => {
    try {
      process.kill(-proc.pid, "SIGKILL");
    } catch {
      // already gone
    }
  };
  process.once("exit", stop);

  const port = await waitFor(() => {
    const file = path.join(profile, "DevToolsActivePort");
    return (
      fs.existsSync(file) && fs.readFileSync(file, "utf8").split("\n")[0].trim()
    );
  });
  if (!port) {
    stop();
    throw new Error(
      `${chrome} did not start (no DevToolsActivePort in ${profile})`,
    );
  }
  const version = await waitFor(async () =>
    (await fetch(`http://127.0.0.1:${port}/json/version`)).json(),
  );
  const ws = new WebSocket(version.webSocketDebuggerUrl);
  await new Promise((resolve, reject) => {
    ws.addEventListener("open", resolve, { once: true });
    ws.addEventListener("error", reject, { once: true });
  });

  let nextId = 0;
  const pending = new Map();
  ws.addEventListener("message", (e) => {
    const m = JSON.parse(e.data);
    if (m.id && pending.has(m.id)) {
      pending.get(m.id)(m);
      pending.delete(m.id);
    }
  });
  const send = (method, params = {}, sessionId) =>
    new Promise((resolve, reject) => {
      const id = ++nextId;
      pending.set(id, (m) =>
        m.error
          ? reject(new Error(`${method}: ${m.error.message}`))
          : resolve(m.result),
      );
      ws.send(JSON.stringify({ id, method, params, sessionId }));
    });

  const { id } = await send("Extensions.loadUnpacked", {
    path: path.resolve(extension),
  });
  await send("Target.setDiscoverTargets", { discover: true });

  async function attach(targetId) {
    const { sessionId } = await send("Target.attachToTarget", {
      targetId,
      flatten: true,
    });
    await send("Runtime.enable", {}, sessionId);
    return {
      evaluate: async (expression) => {
        const r = await send(
          "Runtime.evaluate",
          { expression, awaitPromise: true, returnByValue: true },
          sessionId,
        );
        if (r.exceptionDetails) {
          throw new Error(
            r.exceptionDetails.exception?.description ||
              r.exceptionDetails.text,
          );
        }
        return r.result.value;
      },
    };
  }

  /** Opens `url` in a new tab and returns an evaluator for it, once its document has loaded. */
  async function open(url) {
    const { targetId } = await send("Target.createTarget", { url });
    const page = await attach(targetId);
    await waitFor(() => page.evaluate('document.readyState === "complete"'));
    return page;
  }

  async function serviceWorker() {
    const target = await waitFor(async () =>
      (await send("Target.getTargets")).targetInfos.find(
        (t) =>
          t.type === "service_worker" &&
          t.url === `chrome-extension://${id}/sw.js`,
      ),
    );
    return attach(target.targetId);
  }

  return {
    id,
    origin: `chrome-extension://${id}`,
    send,
    open,
    serviceWorker,
    close() {
      ws.close();
      stop();
      fs.rmSync(profile, { recursive: true, force: true });
    },
  };
}
