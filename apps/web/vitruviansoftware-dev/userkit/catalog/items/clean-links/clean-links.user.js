// ==UserScript==
// @name         Clean links
// @namespace    https://vitruviansoftware.dev/userkit/catalog
// @version      1.0.0
// @description  Strips tracking tags (utm_*, fbclid, gclid and friends) from the address bar and from links before you open or copy them. Everything else in the link is kept.
// @author       Vitruvian Software
// @license      MIT
// @match        *://*/*
// @grant        none
// @run-at       document-start
// ==/UserScript==

(() => {
  "use strict";

  // Parameters that only tell an ad or mail platform where a click came from.
  // Deliberately short: a parameter a site needs to show the page stays.
  const EXACT = new Set([
    "fbclid",
    "gclid",
    "gclsrc",
    "dclid",
    "gbraid",
    "wbraid",
    "msclkid",
    "yclid",
    "twclid",
    "ttclid",
    "li_fat_id",
    "igshid",
    "mc_cid",
    "mc_eid",
    "_hsenc",
    "_hsmi",
    "__hstc",
    "__hssc",
    "__hsfp",
    "mkt_tok",
    "vero_id",
    "vero_conv",
    "oly_anon_id",
    "oly_enc_id",
    "rb_clickid",
    "s_cid",
    "_openstat",
    "wickedid",
    "srsltid",
    "si",
  ]);
  const PREFIXES = ["utm_", "pk_", "mtm_", "hsa_"];
  // "si" is YouTube's and Spotify's share tracker; elsewhere it can mean something.
  const SI_HOSTS = /(^|\.)(youtube\.com|youtu\.be|spotify\.com)$/;

  const tracking = (name, host) => {
    const n = name.toLowerCase();
    if (n === "si") return SI_HOSTS.test(host);
    return EXACT.has(n) || PREFIXES.some((p) => n.startsWith(p));
  };

  /** `href` without its tracking parameters, or null when there is nothing to remove. */
  function clean(href) {
    let url;
    try {
      url = new URL(href, location.href);
    } catch {
      return null;
    }
    if (!/^https?:$/.test(url.protocol) || !url.search) return null;
    const names = [...url.searchParams.keys()];
    const drop = names.filter((n) => tracking(n, url.hostname));
    if (!drop.length) return null;
    for (const n of new Set(drop)) url.searchParams.delete(n);
    return url.href.replace(/\?(?=#|$)/, "");
  }

  function cleanAddressBar() {
    const href = clean(location.href);
    if (href && href !== location.href)
      history.replaceState(history.state, "", href);
  }
  cleanAddressBar();
  // Single-page sites change the address without loading a page.
  window.navigation?.addEventListener("navigatesuccess", cleanAddressBar);

  // Links are cleaned just before they can be used: hovered (which is also
  // when "Copy link address" reads them), focused, pressed or opened in a menu.
  const onLink = (e) => {
    const a = e.target instanceof Element && e.target.closest("a[href]");
    if (!a) return;
    const href = clean(a.href);
    if (href) a.href = href;
  };
  for (const type of [
    "pointerover",
    "focusin",
    "pointerdown",
    "contextmenu",
    "auxclick",
  ]) {
    document.addEventListener(type, onLink, { capture: true, passive: true });
  }
})();
