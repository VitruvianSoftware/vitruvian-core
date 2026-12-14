// ==UserScript==
// @name         Measure and inspect
// @namespace    https://vitruviansoftware.dev/userkit/catalog
// @version      1.0.0
// @description  Alt+Shift+M, then hover anything: see its margin, padding and size, its font and colours. Click to copy a CSS selector for it. Esc to stop.
// @author       Vitruvian Software
// @license      MIT
// @match        *://*/*
// @grant        GM_setClipboard
// @grant        GM_registerMenuCommand
// ==/UserScript==

(() => {
  "use strict";

  let host = null; // the overlay, while measuring
  let current = null;
  let frame = 0;

  // ── Reading an element ─────────────────────────────────────────────────────
  const px = (v) => parseFloat(v) || 0;
  const round = (n) => Math.round(n * 10) / 10;

  function hex(color) {
    const m = color.match(
      /rgba?\(([\d.]+),\s*([\d.]+),\s*([\d.]+)(?:,\s*([\d.]+))?/,
    );
    if (!m) return color;
    const [r, g, b] = m
      .slice(1, 4)
      .map((n) => Math.round(+n).toString(16).padStart(2, "0"));
    const a =
      m[4] === undefined
        ? ""
        : Math.round(+m[4] * 255)
            .toString(16)
            .padStart(2, "0");
    return a === "00" ? "transparent" : `#${r}${g}${b}${a === "ff" ? "" : a}`;
  }

  /** The nearest background colour actually painted behind `el`. */
  function background(el) {
    for (let n = el; n; n = n.parentElement) {
      const c = hex(getComputedStyle(n).backgroundColor);
      if (c !== "transparent") return c;
    }
    return "#ffffff";
  }

  const unique = (sel) => {
    try {
      return document.querySelectorAll(sel).length === 1;
    } catch {
      return false;
    }
  };

  /** A short CSS selector that matches only `el`. */
  function selectorOf(el) {
    if (el.id && unique(`#${CSS.escape(el.id)}`))
      return `#${CSS.escape(el.id)}`;
    const parts = [];
    for (
      let node = el;
      node && node !== document.documentElement;
      node = node.parentElement
    ) {
      if (node.id && unique(`#${CSS.escape(node.id)}`)) {
        parts.unshift(`#${CSS.escape(node.id)}`);
        break;
      }
      let part = node.localName;
      // Classes that look generated (hashes, numbers) change between builds; skip them.
      const classes = [...node.classList]
        .filter((c) => !/\d{3,}|[A-Z].*[a-z].*\d|^css-|^sc-/.test(c))
        .slice(0, 2);
      if (classes.length)
        part += `.${classes.map((c) => CSS.escape(c)).join(".")}`;
      const parent = node.parentElement;
      if (parent) {
        const same = [...parent.children].filter(
          (c) => c.localName === node.localName,
        );
        if (same.length > 1) part += `:nth-of-type(${same.indexOf(node) + 1})`;
      }
      parts.unshift(part);
      if (unique(parts.join(" > "))) break;
    }
    return parts.join(" > ");
  }

  function describe(el) {
    const s = getComputedStyle(el);
    const r = el.getBoundingClientRect();
    const name =
      el.localName +
      (el.id ? `#${el.id}` : "") +
      [...el.classList]
        .slice(0, 3)
        .map((c) => `.${c}`)
        .join("");
    const family = s.fontFamily.split(",")[0].replace(/["']/g, "").trim();
    return {
      name: name.length > 60 ? `${name.slice(0, 57)}…` : name,
      size: `${round(r.width)} × ${round(r.height)}`,
      font: `${px(s.fontSize)}px/${s.lineHeight === "normal" ? "normal" : `${round(px(s.lineHeight))}px`} ${family} ${s.fontWeight}`,
      color: hex(s.color),
      background: background(el),
      box: {
        margin: ["Top", "Right", "Bottom", "Left"].map((d) =>
          px(s[`margin${d}`]),
        ),
        padding: ["Top", "Right", "Bottom", "Left"].map((d) =>
          px(s[`padding${d}`]),
        ),
        border: ["Top", "Right", "Bottom", "Left"].map((d) =>
          px(s[`border${d}Width`]),
        ),
      },
      rect: r,
    };
  }

  // ── The overlay ────────────────────────────────────────────────────────────
  function start() {
    if (host) return;
    host = document.createElement("div");
    host.popover = "manual";
    host.style.cssText =
      "all:initial;position:fixed;inset:0;margin:0;padding:0;border:0;background:transparent;pointer-events:none;width:100vw;height:100vh;overflow:visible";
    const root = host.attachShadow({ mode: "open" });
    root.innerHTML = `<style>
      .b { position: fixed; box-sizing: border-box; }
      .margin { background: rgba(246,178,107,.35); }
      .border { background: rgba(255,229,153,.45); }
      .padding { background: rgba(147,196,125,.45); }
      .content { background: rgba(111,168,220,.45); }
      .tip { position: fixed; max-width: 340px; font: 12px/1.45 ui-monospace, SFMono-Regular, Menlo, monospace; color: #f6f8fa;
        background: rgba(22,27,34,.96); border-radius: 8px; padding: 8px 10px; box-shadow: 0 6px 24px rgba(0,0,0,.35); }
      .tip b { color: #79c0ff; font-weight: 600; } .tip .dim { color: #8b949e; }
      .sw { display: inline-block; width: 10px; height: 10px; border-radius: 2px; vertical-align: -1px; margin-right: 4px; border: 1px solid #fff4; }
      .hint { margin-top: 4px; color: #8b949e; font-family: system-ui, sans-serif; }
    </style>
    <div class="b margin"></div><div class="b border"></div><div class="b padding"></div><div class="b content"></div>
    <div class="tip"></div>`;
    document.documentElement.append(host);
    host.showPopover();
    document.addEventListener("pointermove", onMove, true);
    document.addEventListener("click", onClick, true);
    document.addEventListener("keydown", onKey, true);
  }

  function stop() {
    if (!host) return;
    host.remove();
    host = current = null;
    document.removeEventListener("pointermove", onMove, true);
    document.removeEventListener("click", onClick, true);
    document.removeEventListener("keydown", onKey, true);
  }

  function place(box, left, top, width, height) {
    Object.assign(box.style, {
      left: `${left}px`,
      top: `${top}px`,
      width: `${Math.max(0, width)}px`,
      height: `${Math.max(0, height)}px`,
    });
  }

  function draw(el) {
    const root = host.shadowRoot;
    const d = describe(el);
    const r = d.rect;
    const [mt, mr, mb, ml] = d.box.margin;
    const [bt, br, bb, bl] = d.box.border;
    const [pt, pr, pb, pl] = d.box.padding;
    place(
      root.querySelector(".margin"),
      r.left - ml,
      r.top - mt,
      r.width + ml + mr,
      r.height + mt + mb,
    );
    place(root.querySelector(".border"), r.left, r.top, r.width, r.height);
    place(
      root.querySelector(".padding"),
      r.left + bl,
      r.top + bt,
      r.width - bl - br,
      r.height - bt - bb,
    );
    place(
      root.querySelector(".content"),
      r.left + bl + pl,
      r.top + bt + pt,
      r.width - bl - br - pl - pr,
      r.height - bt - bb - pt - pb,
    );

    const tip = root.querySelector(".tip");
    tip.replaceChildren();
    const line = (...nodes) => {
      const div = document.createElement("div");
      div.append(...nodes);
      tip.append(div);
    };
    const span = (cls, text) =>
      Object.assign(document.createElement(cls === "b" ? "b" : "span"), {
        className: cls === "b" ? "" : cls,
        textContent: text,
      });
    const swatch = (c) =>
      Object.assign(document.createElement("span"), {
        className: "sw",
        style: `background:${c}`,
      });
    line(span("b", d.name), span("dim", `  ${d.size}`));
    line(span("dim", "font "), d.font);
    line(
      span("dim", "color "),
      swatch(d.color),
      d.color,
      span("dim", " on "),
      swatch(d.background),
      d.background,
    );
    const sides = (v) => (v.every((x) => x === v[0]) ? `${v[0]}` : v.join(" "));
    line(
      span("dim", "margin "),
      sides(d.box.margin),
      span("dim", "  padding "),
      sides(d.box.padding),
    );
    tip.append(
      Object.assign(document.createElement("div"), {
        className: "hint",
        textContent: "Click to copy a selector · Esc to stop",
      }),
    );

    // Below the element if it fits, else above, kept on screen.
    const tw = tip.offsetWidth;
    const th = tip.offsetHeight;
    let top = r.bottom + mb + 8;
    if (top + th > innerHeight) top = Math.max(8, r.top - mt - th - 8);
    tip.style.top = `${Math.min(top, innerHeight - th - 8)}px`;
    tip.style.left = `${Math.min(Math.max(8, r.left), innerWidth - tw - 8)}px`;
    host.dataset.size = d.size;
    host.dataset.text = tip.textContent;
  }

  function onMove(e) {
    const el = e.composedPath().find((n) => n instanceof Element && n !== host);
    if (!el || el === current) return;
    current = el;
    cancelAnimationFrame(frame);
    frame = requestAnimationFrame(() => host && current && draw(current));
  }

  function onClick(e) {
    if (!current) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    const sel = selectorOf(current);
    GM_setClipboard(sel);
    const hint = host.shadowRoot.querySelector(".hint");
    hint.textContent = `Copied ${sel}`;
    host.dataset.copied = sel;
  }

  function onKey(e) {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopImmediatePropagation();
      stop();
    }
  }

  const toggle = () => (host ? stop() : start());
  document.addEventListener("keydown", (e) => {
    if (
      e.altKey &&
      e.shiftKey &&
      !e.ctrlKey &&
      !e.metaKey &&
      e.code === "KeyM"
    ) {
      e.preventDefault();
      toggle();
    }
  });
  GM_registerMenuCommand("Measure and inspect (Alt+Shift+M)", toggle);
})();
