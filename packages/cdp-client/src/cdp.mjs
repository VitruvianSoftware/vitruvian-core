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

// A small Chrome DevTools Protocol client for browser tests: start a headless
// Chrome (optionally with an unpacked extension), open pages, run code in them
// before and after they load, and send real keyboard and mouse input.
// Node built-ins only (fetch, WebSocket: Node 22+), so it runs anywhere Node does.
import { spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** Calls `fn` until it returns something truthy, or until `timeout` ms pass. */
export async function waitFor(fn, { timeout = 15000, every = 100 } = {}) {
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

// Key names to the fields Input.dispatchKeyEvent needs for keys that are not
// a single printable character.
const SPECIAL = {
  Escape: { code: "Escape", keyCode: 27 },
  Enter: { code: "Enter", keyCode: 13, text: "\r" },
  Tab: { code: "Tab", keyCode: 9 },
  Backspace: { code: "Backspace", keyCode: 8 },
  ArrowLeft: { code: "ArrowLeft", keyCode: 37 },
  ArrowUp: { code: "ArrowUp", keyCode: 38 },
  ArrowRight: { code: "ArrowRight", keyCode: 39 },
  ArrowDown: { code: "ArrowDown", keyCode: 40 },
};
const PUNCTUATION = {
  "[": ["BracketLeft", 219],
  "]": ["BracketRight", 221],
  "\\": ["Backslash", 220],
  ",": ["Comma", 188],
  ".": ["Period", 190],
  "/": ["Slash", 191],
  ";": ["Semicolon", 186],
  "'": ["Quote", 222],
  "-": ["Minus", 189],
  "=": ["Equal", 187],
  " ": ["Space", 32],
};
const MODIFIER_BITS = { alt: 1, ctrl: 2, meta: 4, shift: 8 };

/** The Input.dispatchKeyEvent fields for `key` ("a", "]", "Escape") with `mods`. */
export function keyFields(key, mods = {}) {
  const modifiers = Object.entries(MODIFIER_BITS).reduce(
    (bits, [name, bit]) => bits | (mods[name] ? bit : 0),
    0,
  );
  if (SPECIAL[key]) {
    const { code, keyCode, text } = SPECIAL[key];
    return { key, code, windowsVirtualKeyCode: keyCode, modifiers, text };
  }
  let code;
  let keyCode;
  if (/^[a-z]$/i.test(key)) {
    code = `Key${key.toUpperCase()}`;
    keyCode = key.toUpperCase().charCodeAt(0);
  } else if (/^[0-9]$/.test(key)) {
    code = `Digit${key}`;
    keyCode = key.charCodeAt(0);
  } else if (PUNCTUATION[key]) {
    [code, keyCode] = PUNCTUATION[key];
  } else {
    throw new Error(`keyFields: no key code for ${JSON.stringify(key)}`);
  }
  // A chord with Ctrl, Alt or Meta types nothing.
  const types = !(mods.ctrl || mods.alt || mods.meta);
  const text = types ? (mods.shift ? key.toUpperCase() : key) : undefined;
  return {
    key: text ?? key,
    code,
    windowsVirtualKeyCode: keyCode,
    modifiers,
    text,
  };
}

/**
 * Starts headless Chrome. `chrome` defaults to $CHROME_BIN, then google-chrome.
 * With `extension`, loads that unpacked extension and returns its id.
 */
export async function launch({
  chrome = process.env.CHROME_BIN || "google-chrome",
  extension,
  args = [],
} = {}) {
  const profile = fs.mkdtempSync(path.join(os.tmpdir(), "cdp-client-"));
  // Port 0: Chrome picks a free port and writes it to DevToolsActivePort.
  // detached: its own process group, so close() also ends the real browser when
  // `chrome` is a wrapper script (google-chrome is one).
  const proc = spawn(
    chrome,
    [
      "--headless=new",
      `--user-data-dir=${profile}`,
      "--remote-debugging-port=0",
      // Chrome 137+ ignores --load-extension; Extensions.loadUnpacked needs this.
      ...(extension ? ["--enable-unsafe-extension-debugging"] : []),
      "--no-first-run",
      "--no-default-browser-check",
      "--no-sandbox",
      "--window-size=1280,900",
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
  const listeners = new Set();
  ws.addEventListener("message", (e) => {
    const m = JSON.parse(e.data);
    if (m.id && pending.has(m.id)) {
      pending.get(m.id)(m);
      pending.delete(m.id);
    } else if (m.method) {
      for (const fn of listeners) fn(m);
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
  /** Calls fn(params) for each `method` event (of `sessionId`, if given). Returns an unsubscribe. */
  const on = (method, fn, sessionId) => {
    const listener = (m) =>
      m.method === method &&
      (!sessionId || m.sessionId === sessionId) &&
      fn(m.params);
    listeners.add(listener);
    return () => listeners.delete(listener);
  };

  let id;
  if (extension) {
    ({ id } = await send("Extensions.loadUnpacked", {
      path: path.resolve(extension),
    }));
  }
  await send("Target.setDiscoverTargets", { discover: true });

  async function attach(targetId) {
    const { sessionId } = await send("Target.attachToTarget", {
      targetId,
      flatten: true,
    });
    const s = (method, params) => send(method, params, sessionId);
    await s("Runtime.enable");
    const errors = [];
    on(
      "Runtime.exceptionThrown",
      (p) => errors.push(p.exceptionDetails),
      sessionId,
    );
    const evaluate = async (expression) => {
      const r = await s("Runtime.evaluate", {
        expression,
        awaitPromise: true,
        returnByValue: true,
        userGesture: true,
      });
      if (r.exceptionDetails) {
        throw new Error(
          r.exceptionDetails.exception?.description || r.exceptionDetails.text,
        );
      }
      return r.result.value;
    };
    const page = {
      targetId,
      sessionId,
      send: s,
      evaluate,
      /** Uncaught exceptions the page has thrown so far. */
      errors,
      /** Navigates and waits for the load event. */
      async goto(url) {
        await s("Page.enable");
        const loaded = new Promise((resolve) => {
          const off = on(
            "Page.loadEventFired",
            () => (off(), resolve()),
            sessionId,
          );
        });
        await s("Page.navigate", { url });
        await loaded;
      },
      /** Presses and releases `key` with modifiers: press("d", {alt: true, shift: true}). */
      async press(key, mods = {}) {
        const fields = keyFields(key, mods);
        await s("Input.dispatchKeyEvent", {
          type: fields.text ? "keyDown" : "rawKeyDown",
          ...fields,
        });
        await s("Input.dispatchKeyEvent", {
          type: "keyUp",
          ...fields,
          text: undefined,
        });
      },
      /** Types text into the focused element, one character at a time. */
      async type(text) {
        for (const ch of text) await s("Input.insertText", { text: ch });
      },
      async mouse(
        type,
        x,
        y,
        { button = "none", clickCount = 0, modifiers = 0 } = {},
      ) {
        await s("Input.dispatchMouseEvent", {
          type,
          x,
          y,
          button,
          clickCount,
          modifiers,
        });
      },
      async click(x, y) {
        await page.mouse("mouseMoved", x, y);
        await page.mouse("mousePressed", x, y, {
          button: "left",
          clickCount: 1,
        });
        await page.mouse("mouseReleased", x, y, {
          button: "left",
          clickCount: 1,
        });
      },
      /** The centre of the first element matching `selector`, in viewport pixels. */
      async center(selector) {
        const box = await evaluate(`(() => {
          const r = document.querySelector(${JSON.stringify(selector)})?.getBoundingClientRect();
          return r && { x: r.x + r.width / 2, y: r.y + r.height / 2 };
        })()`);
        if (!box) throw new Error(`no element matches ${selector}`);
        return box;
      },
      async screenshot(file) {
        const { data } = await s("Page.captureScreenshot", { format: "png" });
        fs.writeFileSync(file, Buffer.from(data, "base64"));
      },
      close: () => send("Target.closeTarget", { targetId }),
    };
    return page;
  }

  /**
   * Opens `url` in a new tab and returns its page once the document has loaded.
   * `init` scripts run in every document the tab loads, before the page's own.
   */
  async function open(url, { init = [] } = {}) {
    const { targetId } = await send("Target.createTarget", {
      url: "about:blank",
    });
    const page = await attach(targetId);
    await page.send("Page.enable");
    for (const source of init) {
      await page.send("Page.addScriptToEvaluateOnNewDocument", { source });
    }
    await page.goto(url);
    return page;
  }

  async function serviceWorker() {
    const target = await waitFor(async () =>
      (await send("Target.getTargets")).targetInfos.find(
        (t) =>
          t.type === "service_worker" &&
          t.url.startsWith(`chrome-extension://${id}/`),
      ),
    );
    return attach(target.targetId);
  }

  return {
    id,
    origin: id && `chrome-extension://${id}`,
    send,
    on,
    open,
    attach,
    serviceWorker,
    close() {
      ws.close();
      stop();
      fs.rmSync(profile, { recursive: true, force: true });
    },
  };
}
