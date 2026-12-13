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

// The Userkit catalog, without any page around it: fetching the signed index
// and checking it, checking an item's file against its sha256, which items fit
// a page's address, and comparing versions. catalog.js (the Catalog tab) and
// install.html use it; tests/catalog-core.test.mjs tests it in Node.
//
// The catalog is published by vitruvian-core's catalog-publish workflow:
// index.json, index.json.sig (the Ed25519 signature of index.json's exact
// bytes, in base64) and each item's code file. Nothing is used until the
// signature checks out with the public key Userkit is built with
// (tenants.json "catalog".publicKey), and no file is handed to a tenant until
// its sha256 matches the index.
"use strict";

(function (root) {
  const CACHE = "userkit:catalog-cache";
  const MAX_AGE = 6 * 60 * 60 * 1000;

  const fromBase64 = (b64) =>
    Uint8Array.from(atob(b64.trim()), (c) => c.charCodeAt(0));
  const hex = (buf) =>
    [...new Uint8Array(buf)]
      .map((b) => b.toString(16).padStart(2, "0"))
      .join("");

  /** Whether `sigText` is `publicKeyB64`'s Ed25519 signature of `bytes`. */
  async function verify(bytes, sigText, publicKeyB64) {
    let key;
    try {
      key = await crypto.subtle.importKey(
        "raw",
        fromBase64(publicKeyB64),
        { name: "Ed25519" },
        false,
        ["verify"],
      );
    } catch (err) {
      throw new Error(
        `This browser cannot check Ed25519 signatures (${err.name}). Update Chrome to use the catalog.`,
      );
    }
    let sig;
    try {
      sig = fromBase64(sigText);
    } catch {
      return false;
    }
    return (
      sig.length === 64 &&
      crypto.subtle.verify({ name: "Ed25519" }, key, sig, bytes)
    );
  }

  const sha256 = async (bytes) =>
    hex(await crypto.subtle.digest("SHA-256", bytes));

  /** Parses and checks a verified index. Throws when it is not one Userkit can read. */
  function parseIndex(text) {
    const index = JSON.parse(text);
    if (index.format !== 1 || !Array.isArray(index.items)) {
      throw new Error(
        "The catalog is in a newer format than this Userkit reads. Update Userkit.",
      );
    }
    return index;
  }

  /**
   * The catalog at `indexUrl`, signed with `publicKey`: {index, text, sig,
   * fetchedAt, url}. Throws with a sentence a person can act on.
   */
  async function fetchCatalog(indexUrl, publicKey, fetchImpl = fetch) {
    let res;
    let sigRes;
    try {
      [res, sigRes] = await Promise.all([
        fetchImpl(indexUrl, { cache: "no-cache" }),
        fetchImpl(`${indexUrl}.sig`, { cache: "no-cache" }),
      ]);
    } catch {
      throw new Error(
        "Could not reach the catalog. Check your connection and try again.",
      );
    }
    if (!res.ok || !sigRes.ok) {
      throw new Error(
        `The catalog is not available right now (HTTP ${res.ok ? sigRes.status : res.status}).`,
      );
    }
    const bytes = new Uint8Array(await res.arrayBuffer());
    const sig = await sigRes.text();
    if (!(await verify(bytes, sig, publicKey))) {
      throw new Error(
        "The catalog's signature does not check out, so Userkit will not use it.",
      );
    }
    const text = new TextDecoder().decode(bytes);
    return {
      index: parseIndex(text),
      text,
      sig,
      fetchedAt: Date.now(),
      url: indexUrl,
    };
  }

  /**
   * The catalog, from this page's cache when it is fresh and still verifies,
   * otherwise from the network. With `refresh`, always from the network.
   * Falls back to a cached copy, marked `stale`, when the network fails.
   */
  async function loadCatalog({
    indexUrl,
    publicKey,
    refresh = false,
    storage = root.localStorage,
    fetchImpl,
  }) {
    let cached = null;
    try {
      const c = JSON.parse(storage.getItem(CACHE) || "null");
      if (
        c &&
        c.url === indexUrl &&
        (await verify(new TextEncoder().encode(c.text), c.sig, publicKey))
      ) {
        cached = { ...c, index: parseIndex(c.text) };
      }
    } catch {
      cached = null;
    }
    if (cached && !refresh && Date.now() - cached.fetchedAt < MAX_AGE)
      return cached;
    try {
      const fresh = await fetchCatalog(indexUrl, publicKey, fetchImpl);
      try {
        storage.setItem(
          CACHE,
          JSON.stringify({
            url: fresh.url,
            text: fresh.text,
            sig: fresh.sig,
            fetchedAt: fresh.fetchedAt,
          }),
        );
      } catch {
        /* storage full or unavailable: carry on without a cache */
      }
      return fresh;
    } catch (err) {
      if (cached) return { ...cached, stale: err.message };
      throw err;
    }
  }

  /** Where an item's file is: next to the index it came from. */
  const fileUrl = (catalog, item) => new URL(item.file, catalog.url).href;

  /** The item's code, fetched and checked against the index's sha256. */
  async function fetchItem(catalog, item, fetchImpl = fetch) {
    const url = fileUrl(catalog, item);
    const res = await fetchImpl(url, { cache: "no-cache" });
    if (!res.ok)
      throw new Error(`Could not download ${item.name} (HTTP ${res.status}).`);
    const bytes = new Uint8Array(await res.arrayBuffer());
    if ((await sha256(bytes)) !== item.sha256) {
      throw new Error(
        `${item.name} is not the file the catalog lists, so Userkit will not install it.`,
      );
    }
    return { url, code: new TextDecoder().decode(bytes) };
  }

  // ── Where an item runs ────────────────────────────────────────────────────

  const escapeRe = (s) => s.replace(/[.+?^${}()|[\]\\]/g, "\\$&");

  /** Whether `url` matches Chrome match pattern `pattern`. */
  function matchPattern(pattern, url) {
    let u;
    try {
      u = new URL(url);
    } catch {
      return false;
    }
    if (pattern === "<all_urls>") return /^(https?|file):$/.test(u.protocol);
    const m = pattern.match(/^(\*|https?|file):\/\/([^/]*)(\/.*)$/);
    if (!m) return false;
    const [, scheme, host, path] = m;
    const proto = u.protocol.slice(0, -1);
    if (scheme === "*" ? !/^https?$/.test(proto) : scheme !== proto)
      return false;
    if (scheme !== "file") {
      const hostname = u.hostname;
      const want = host.replace(/:\d+$/, "");
      if (want !== "*") {
        if (want.startsWith("*.")) {
          const base = want.slice(2);
          if (hostname !== base && !hostname.endsWith(`.${base}`)) return false;
        } else if (hostname !== want) {
          return false;
        }
      }
    }
    const re = new RegExp(`^${path.split("*").map(escapeRe).join(".*")}$`);
    return re.test(u.pathname + u.search);
  }

  /** Whether a style's @-moz-document entry covers `url`, as Stylus decides. */
  function matchStyleSite(site, url) {
    let u;
    try {
      u = new URL(url);
    } catch {
      return false;
    }
    if (site.domain !== undefined)
      return (
        u.hostname === site.domain || u.hostname.endsWith(`.${site.domain}`)
      );
    if (site.urlPrefix !== undefined) return url.startsWith(site.urlPrefix);
    if (site.url !== undefined) return url === site.url;
    if (site.regexp !== undefined) {
      try {
        return new RegExp(`^(?:${site.regexp})$`).test(url);
      } catch {
        return false;
      }
    }
    return false;
  }

  /**
   * How an item relates to a page: "site" when it is made for that page,
   * "everywhere" when it runs on every site, or null.
   */
  function fit(item, url) {
    if (!url || !/^(https?|file):/.test(url)) return null;
    if (item.kind === "script") {
      if (
        item.sites.some(
          (s) => s.excludeMatch && matchPattern(s.excludeMatch, url),
        )
      )
        return null;
      if (item.everywhere) return "everywhere";
      return item.sites.some((s) => s.match && matchPattern(s.match, url))
        ? "site"
        : null;
    }
    if (item.sites.some((s) => matchStyleSite(s, url))) return "site";
    return item.everywhere ? "everywhere" : null;
  }

  /** -1, 0 or 1 comparing MAJOR.MINOR.PATCH versions. */
  function compareVersions(a, b) {
    const pa = String(a).split(".").map(Number);
    const pb = String(b).split(".").map(Number);
    for (let i = 0; i < Math.max(pa.length, pb.length); i++) {
      const d = (pa[i] || 0) - (pb[i] || 0);
      if (d) return d < 0 ? -1 : 1;
    }
    return 0;
  }

  // ── Talking to the tenants ────────────────────────────────────────────────
  // Userkit routes a message by its shape: with a "cmd" to Violentmonkey,
  // without one to Stylus (tenants.json "messages").

  /** Violentmonkey's answer to `cmd`; it replies [result, error]. */
  async function askViolentmonkey(
    cmd,
    data,
    send = (m) => chrome.runtime.sendMessage(m),
  ) {
    const reply = await send({ cmd, data });
    if (!Array.isArray(reply))
      throw new Error(`Violentmonkey did not answer ${cmd}.`);
    if (reply[1])
      throw new Error(Array.isArray(reply[1]) ? reply[1][0] : String(reply[1]));
    return reply[0];
  }

  /** Stylus's answer to API call `path`; it replies {data} or {error}. */
  async function askStylus(
    path,
    args,
    send = (m) => chrome.runtime.sendMessage(m),
  ) {
    const reply = await send({ data: { method: "invokeAPI", path, args } });
    if (!reply || typeof reply !== "object")
      throw new Error(`Stylus did not answer ${path}.`);
    if (reply.error)
      throw new Error(reply.error.message || String(reply.error));
    return reply.data;
  }

  /** The installed version of a catalog item, or null. */
  async function installedVersion(item, send) {
    const meta = {
      name: item.name,
      namespace: "https://vitruviansoftware.dev/userkit/catalog",
    };
    if (item.kind === "script")
      return (await askViolentmonkey("GetScriptVer", { meta }, send)) ?? null;
    return (
      (await askStylus("styles.find", [meta, "usercssData"], send))?.usercssData
        ?.version ?? null
    );
  }

  root.__userkitCatalog = {
    NAMESPACE: "https://vitruviansoftware.dev/userkit/catalog",
    verify,
    sha256,
    parseIndex,
    fetchCatalog,
    loadCatalog,
    fileUrl,
    fetchItem,
    matchPattern,
    matchStyleSite,
    fit,
    compareVersions,
    askViolentmonkey,
    askStylus,
    installedVersion,
  };
})(globalThis);
