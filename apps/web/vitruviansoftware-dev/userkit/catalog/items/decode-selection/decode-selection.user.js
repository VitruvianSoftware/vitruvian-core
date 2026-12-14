// ==UserScript==
// @name         Decode what you select
// @namespace    https://vitruviansoftware.dev/userkit/catalog
// @version      1.0.0
// @description  Select a Unix timestamp, date, JWT, Base64, URL-encoded text or colour on any page and see it decoded right there, with a copy button. Nothing leaves the page.
// @author       Vitruvian Software
// @license      MIT
// @match        *://*/*
// @grant        GM_setClipboard
// ==/UserScript==

(() => {
  "use strict";

  const MAX = 4096;

  // ── Decoders: each returns [label, value] rows, or nothing ──────────────────
  const rtf = new Intl.RelativeTimeFormat(undefined, { numeric: "auto" });
  function relative(date) {
    const s = (date.getTime() - Date.now()) / 1000;
    const units = [
      ["year", 31536000],
      ["month", 2592000],
      ["week", 604800],
      ["day", 86400],
      ["hour", 3600],
      ["minute", 60],
      ["second", 1],
    ];
    const [unit, size] =
      units.find(([, n]) => Math.abs(s) >= n) || units.at(-1);
    return rtf.format(Math.round(s / size), unit);
  }
  const local = (d) =>
    d.toLocaleString(undefined, { dateStyle: "full", timeStyle: "long" });
  const dateRows = (d) => [
    ["Local", local(d)],
    ["UTC", d.toISOString()],
    ["Relative", relative(d)],
  ];

  function timestamp(text) {
    if (!/^\d{10}(\d{3})?$/.test(text)) return null;
    const ms = text.length === 13 ? +text : +text * 1000;
    // 2001 to 2100: a ten-digit number outside that is rarely a time.
    if (ms < 978307200000 || ms > 4102444800000) return null;
    return {
      title: `Unix time (${text.length === 13 ? "milliseconds" : "seconds"})`,
      rows: dateRows(new Date(ms)),
    };
  }

  function isoDate(text) {
    if (
      !/^\d{4}-\d{2}-\d{2}([T ]\d{2}:\d{2}(:\d{2}(\.\d+)?)?(Z|[+-]\d{2}:?\d{2})?)?$/.test(
        text,
      )
    )
      return null;
    const d = new Date(text.replace(" ", "T"));
    return Number.isNaN(d.getTime())
      ? null
      : {
          title: "Date",
          rows: [
            ...dateRows(d),
            ["Unix seconds", String(Math.floor(d.getTime() / 1000))],
          ],
        };
  }

  function base64Bytes(s) {
    const std = s.replace(/-/g, "+").replace(/_/g, "/");
    const padded = std + "===".slice((std.length + 3) % 4);
    const bin = atob(padded);
    return Uint8Array.from(bin, (c) => c.charCodeAt(0));
  }
  const utf8 = new TextDecoder("utf-8", { fatal: true });
  /** Decoded text if the bytes are UTF-8 and mostly printable, else null. */
  function printable(bytes) {
    let text;
    try {
      text = utf8.decode(bytes);
    } catch {
      return null;
    }
    const bad = [...text].filter((c) =>
      /[\u0000-\u0008\u000e-\u001f\u007f�]/.test(c),
    ).length;
    return text.length && bad / text.length < 0.02 ? text : null;
  }

  function jwt(text) {
    const parts = text.split(".");
    if (
      parts.length !== 3 ||
      !parts.every((p) => /^[\w-]*$/.test(p)) ||
      !parts[0] ||
      !parts[1]
    )
      return null;
    try {
      const header = JSON.parse(printable(base64Bytes(parts[0])));
      const payload = JSON.parse(printable(base64Bytes(parts[1])));
      if (!header || typeof header !== "object" || !("alg" in header))
        return null;
      const rows = [
        ["Header", JSON.stringify(header, null, 2)],
        ["Payload", JSON.stringify(payload, null, 2)],
      ];
      for (const claim of ["exp", "iat", "nbf"]) {
        if (typeof payload[claim] === "number") {
          const d = new Date(payload[claim] * 1000);
          rows.push([claim, `${d.toISOString()} (${relative(d)})`]);
        }
      }
      if (typeof payload.exp === "number")
        rows.push([
          "Status",
          payload.exp * 1000 < Date.now() ? "expired" : "not expired",
        ]);
      return { title: "JSON Web Token · signature not checked", rows };
    } catch {
      return null;
    }
  }

  function base64(text) {
    if (
      text.length < 12 ||
      text.length % 4 === 1 ||
      !/^[A-Za-z0-9+/_-]+={0,2}$/.test(text)
    )
      return null;
    if (!/[0-9+/=_-]/.test(text) && !/[a-z][A-Z]|[A-Z]{2}[a-z]/.test(text))
      return null; // plain words
    let decoded;
    try {
      decoded = printable(base64Bytes(text.replace(/=+$/, "")));
    } catch {
      return null;
    }
    if (!decoded || decoded.length < 4) return null;
    const rows = [["Text", decoded]];
    try {
      rows.push(["JSON", JSON.stringify(JSON.parse(decoded), null, 2)]);
    } catch {
      /* not JSON */
    }
    return { title: "Base64", rows };
  }

  function urlEncoded(text) {
    if (!/%[0-9a-f]{2}/i.test(text)) return null;
    try {
      const decoded = decodeURIComponent(text.replace(/\+/g, " "));
      return decoded === text
        ? null
        : { title: "URL-encoded", rows: [["Text", decoded]] };
    } catch {
      return null;
    }
  }

  function colour(text) {
    if (
      !/^(#[0-9a-f]{3,4}|#[0-9a-f]{6}|#[0-9a-f]{8}|rgba?\([^)]{5,40}\)|hsla?\([^)]{5,40}\))$/i.test(
        text,
      )
    )
      return null;
    if (!CSS.supports("color", text)) return null;
    const probe = document.createElement("i");
    probe.style.color = text;
    document.documentElement.append(probe);
    const rgb = getComputedStyle(probe).color;
    probe.remove();
    const [r, g, b, a = 1] = rgb.match(/[\d.]+/g).map(Number);
    const hex = `#${[r, g, b].map((n) => n.toString(16).padStart(2, "0")).join("")}${
      a < 1
        ? Math.round(a * 255)
            .toString(16)
            .padStart(2, "0")
        : ""
    }`;
    const max = Math.max(r, g, b) / 255;
    const min = Math.min(r, g, b) / 255;
    const l = (max + min) / 2;
    const d = max - min;
    let h = 0;
    if (d) {
      const [rr, gg, bb] = [r, g, b].map((n) => n / 255);
      h =
        max === rr
          ? ((gg - bb) / d) % 6
          : max === gg
            ? (bb - rr) / d + 2
            : (rr - gg) / d + 4;
    }
    const s = d ? d / (1 - Math.abs(2 * l - 1)) : 0;
    const hsl = `hsl(${Math.round((h * 60 + 360) % 360)} ${Math.round(s * 100)}% ${Math.round(l * 100)}%${a < 1 ? ` / ${a}` : ""})`;
    return {
      title: "Colour",
      swatch: rgb,
      rows: [
        ["Hex", hex],
        ["RGB", rgb],
        ["HSL", hsl],
      ],
    };
  }

  const DECODERS = [jwt, timestamp, isoDate, colour, urlEncoded, base64];
  const decode = (text) => {
    for (const fn of DECODERS) {
      const r = fn(text);
      if (r) return r;
    }
    return null;
  };

  // ── The card ───────────────────────────────────────────────────────────────
  let card = null;
  function hide() {
    card?.remove();
    card = null;
  }

  function show(result, rect) {
    hide();
    card = document.createElement("div");
    card.popover = "manual";
    card.dataset.userkitDecode = result.title;
    card.style.cssText =
      "all:initial;position:fixed;margin:0;padding:0;border:0;background:transparent;overflow:visible";
    const root = card.attachShadow({ mode: "open" });
    root.innerHTML = `<style>
      .c { width: max-content; max-width: min(460px, 90vw); max-height: 50vh; overflow: auto; font: 13px/1.4 system-ui, sans-serif;
        color: #1f2328; background: #fff; border: 1px solid #d0d7de; border-radius: 10px; box-shadow: 0 8px 28px rgba(0,0,0,.18); }
      h1 { all: unset; display: flex; align-items: center; gap: 6px; padding: 7px 10px; font-weight: 600; font-size: 12px;
        color: #57606a; border-bottom: 1px solid #d0d7de; }
      .sw { width: 14px; height: 14px; border-radius: 3px; border: 1px solid #0002; }
      .r { display: grid; grid-template-columns: auto 1fr auto; gap: 8px; align-items: start; padding: 6px 10px; }
      .r + .r { border-top: 1px solid #eaeef2; }
      .k { color: #57606a; font-size: 12px; padding-top: 1px; }
      .v { font: 12px/1.45 ui-monospace, SFMono-Regular, Menlo, monospace; white-space: pre-wrap; word-break: break-word; }
      button { font: 11px system-ui, sans-serif; padding: 2px 7px; border-radius: 5px; border: 1px solid #d0d7de; background: #f6f8fa; color: inherit; cursor: pointer; }
      @media (prefers-color-scheme: dark) {
        .c { color: #e6edf3; background: #161b22; border-color: #30363d; } h1, .k { color: #8b949e; }
        h1 { border-color: #30363d; } .r + .r { border-color: #21262d; } button { background: #21262d; border-color: #30363d; } }
    </style><div class="c" role="dialog" aria-label="Decoded selection"><h1></h1></div>`;
    const box = root.querySelector(".c");
    const h1 = root.querySelector("h1");
    if (result.swatch)
      h1.append(
        Object.assign(document.createElement("span"), {
          className: "sw",
          style: `background:${result.swatch}`,
        }),
      );
    h1.append(result.title);
    for (const [label, value] of result.rows) {
      const row = document.createElement("div");
      row.className = "r";
      const copy = Object.assign(document.createElement("button"), {
        type: "button",
        textContent: "Copy",
      });
      copy.onclick = (e) => {
        e.stopPropagation();
        GM_setClipboard(value);
        copy.textContent = "Copied";
      };
      row.append(
        Object.assign(document.createElement("span"), {
          className: "k",
          textContent: label,
        }),
        Object.assign(document.createElement("span"), {
          className: "v",
          textContent: value,
        }),
        copy,
      );
      box.append(row);
    }
    // Keep clicks inside the card from clearing the selection under it.
    card.addEventListener("mousedown", (e) => e.preventDefault());
    document.documentElement.append(card);
    card.showPopover();
    const w = box.offsetWidth;
    const h = box.offsetHeight;
    let top = rect.bottom + 8;
    if (top + h > innerHeight - 8) top = Math.max(8, rect.top - h - 8);
    card.style.top = `${top}px`;
    card.style.left = `${Math.min(Math.max(8, rect.left), innerWidth - w - 8)}px`;
  }

  function check() {
    const sel = getSelection();
    const text = sel && !sel.isCollapsed ? sel.toString().trim() : "";
    if (
      !text ||
      text.length > MAX ||
      /\s/.test(text.replace(/^rgba?\(.*\)$|^hsla?\(.*\)$/, ""))
    )
      return hide();
    const node =
      sel.anchorNode?.nodeType === 1
        ? sel.anchorNode
        : sel.anchorNode?.parentElement;
    if (node?.closest("input, textarea, [contenteditable]")) return hide();
    const result = decode(text);
    if (!result) return hide();
    show(result, sel.getRangeAt(0).getBoundingClientRect());
  }

  // After a selection is made, not while it is being dragged out.
  let timer;
  document.addEventListener("mouseup", (e) => {
    if (card && e.composedPath().includes(card)) return;
    clearTimeout(timer);
    timer = setTimeout(check, 10);
  });
  document.addEventListener("keyup", (e) => {
    if (e.key === "Escape") return hide();
    if (e.shiftKey || e.key === "Shift") {
      clearTimeout(timer);
      timer = setTimeout(check, 10);
    }
  });
  document.addEventListener("selectionchange", () => {
    if (card && getSelection()?.isCollapsed) hide();
  });
  addEventListener("scroll", hide, { passive: true });
})();
