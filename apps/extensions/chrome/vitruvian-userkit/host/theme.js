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

// Userkit's theme, in the design system's terms: "system" (the default)
// follows the operating system, "light" and "dark" pin one. Userkit's own
// pages load this first, as a plain script in <head>, so they paint in the
// right theme. It sets two attributes on <html>:
//   data-theme     read by the design system's tokens.css;
//   data-ui-theme  "light" or "dark", read by Stylus pages shown in this
//                  page's frames (Stylus copies its parent's theme when framed).
// The choice lives in localStorage, which every Userkit page shares, so the
// popup and the dashboard always agree.
(function (G) {
  "use strict";

  const KEY = "userkit:theme";
  const MODES = Object.freeze(["system", "light", "dark"]);
  const root = G.document.documentElement;
  const dark = G.matchMedia("(prefers-color-scheme: dark)");
  const listeners = new Set();

  function stored() {
    try {
      const value = G.localStorage.getItem(KEY);
      return MODES.includes(value) ? value : "system";
    } catch {
      return "system"; // storage can be unavailable; the default still works
    }
  }

  let mode = stored();
  const resolved = () =>
    mode === "system" ? (dark.matches ? "dark" : "light") : mode;

  function apply() {
    root.dataset.theme = mode;
    root.dataset.uiTheme = resolved();
    for (const fn of listeners) fn(mode, resolved());
  }

  dark.addEventListener("change", () => {
    if (mode === "system") apply();
  });
  // Another Userkit page changed it.
  G.addEventListener("storage", (e) => {
    if (e.key === KEY) {
      mode = stored();
      apply();
    }
  });
  apply();

  (G.__userkit ||= {}).theme = Object.freeze({
    MODES,
    get: () => mode,
    resolved,
    set(next) {
      if (!MODES.includes(next))
        throw new RangeError(`unknown theme ${JSON.stringify(next)}`);
      mode = next;
      try {
        G.localStorage.setItem(KEY, next);
      } catch {
        /* still applies to this page */
      }
      apply();
    },
    /** fn(mode, resolved) runs on every change, including system flips. */
    onChange(fn) {
      listeners.add(fn);
    },
  });
})(globalThis);
