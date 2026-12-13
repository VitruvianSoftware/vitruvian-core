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

// Vitruvian Userkit page shim. tools/assemble.mjs puts it first in every
// tenant page (`<script src="/userkit/page-shim.js" data-tenant="…">`), after
// config.js and tenant-chrome.js, so the page's own scripts see the tenant's
// `chrome` from their first line.
(function (G) {
  "use strict";

  const script = document.currentScript;
  const userkit = G.__userkit;
  const entry = userkit.config.tenants.find(
    (t) => t.id === script.dataset.tenant,
  );
  const tenant = userkit.tenantFromConfig(entry);
  const tenantChrome = userkit.makeTenantChrome(G.chrome, tenant);

  Object.defineProperty(G, "chrome", {
    value: tenantChrome,
    writable: true,
    configurable: true,
  });

  const Base = G.BroadcastChannel;
  G.BroadcastChannel = class extends Base {
    constructor(name) {
      super(`${tenant.id}:${name}`);
    }
  };

  // Tenant popups and pages run inside Userkit's own popup and dashboard frames.
  // window.close() in a frame does nothing, so it asks the frame's owner instead.
  if (G.top !== G) {
    G.close = () =>
      G.parent.postMessage({ [userkit.HOST_KEY]: "close" }, G.location.origin);

    // Their popups are sized for a toolbar popup of their own; inside Userkit's
    // frame they fill it instead (framed.css, keyed by data-userkit-framed).
    let inShell = false;
    try {
      inShell = G.parent.location.pathname === "/userkit/shell.html";
    } catch {
      /* a cross-origin parent is not Userkit */
    }
    if (inShell) {
      document.documentElement.dataset.userkitFramed = tenant.id;
      const link = document.createElement("link");
      link.rel = "stylesheet";
      link.href = "/userkit/framed.css";
      (document.head || document.documentElement).append(link);
    }
  }
})(globalThis);
