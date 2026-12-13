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

// Opens and closes tenant offscreen pages as frames of Userkit's single
// offscreen document, at the service-worker host's request (sw-host.js).
"use strict";

const HOST = "__userkit";
const frames = new Map(); // path -> Promise<HTMLIFrameElement>

function open(path) {
  if (!frames.has(path)) {
    frames.set(
      path,
      new Promise((resolve, reject) => {
        const frame = document.createElement("iframe");
        frame.src = path;
        frame.onload = () => resolve(frame);
        frame.onerror = reject;
        document.body.appendChild(frame);
      }),
    );
  }
  return frames.get(path);
}

async function close(path) {
  const frame = await frames.get(path);
  frames.delete(path);
  frame?.remove();
}

chrome.runtime.onMessage.addListener((msg, sender, respond) => {
  if (!msg || !msg[HOST] || sender.id !== chrome.runtime.id) return undefined;
  const op =
    msg[HOST] === "offscreen-open"
      ? open
      : msg[HOST] === "offscreen-close"
        ? close
        : null;
  if (!op) return undefined;
  op(msg.url).then(
    () => respond(true),
    (err) => respond({ error: String(err) }),
  );
  return true;
});
