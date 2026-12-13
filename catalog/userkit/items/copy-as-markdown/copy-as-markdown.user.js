// ==UserScript==
// @name         Copy as Markdown
// @namespace    https://vitruviansoftware.dev/userkit/catalog
// @version      1.0.0
// @description  Alt+Shift+C copies what you selected as Markdown, with links, lists, code and tables intact. With nothing selected, it copies a link to the page.
// @author       Vitruvian Software
// @license      MIT
// @match        *://*/*
// @grant        GM_setClipboard
// @grant        GM_registerMenuCommand
// ==/UserScript==

(() => {
  "use strict";

  const abs = (url) => {
    try {
      return new URL(url, location.href).href;
    } catch {
      return url;
    }
  };
  const escapeText = (s) => s.replace(/([\\`*_[\]])/g, "\\$1");
  // A <br> is kept as BR (a private-use character, not whitespace) until the
  // whitespace around it is collapsed, then becomes Markdown's hard break.
  const BR = "\uE000";
  const inlineTrim = (s) => s.replace(/\s+/g, " ").trim();
  const hardBreaks = (s) => s.replace(/ ?\uE000 ?/g, "  \n");
  const fence = (code) => {
    const longest = Math.max(
      2,
      ...(code.match(/`+/g) || []).map((m) => m.length),
    );
    return "`".repeat(longest + 1);
  };

  /** Markdown for the inline content of `node`. */
  function inline(node) {
    let out = "";
    for (const child of node.childNodes) {
      if (child.nodeType === 3) {
        out += escapeText(child.textContent.replace(/\s+/g, " "));
        continue;
      }
      if (child.nodeType !== 1) continue;
      const tag = child.tagName.toLowerCase();
      const inner = () => inline(child);
      if (tag === "br") out += BR;
      else if (tag === "a" && child.getAttribute("href")) {
        const text = inlineTrim(inner()) || abs(child.getAttribute("href"));
        out += `[${text}](${abs(child.getAttribute("href")).replace(/\)/g, "%29")})`;
      } else if (tag === "strong" || tag === "b") out += wrap(inner(), "**");
      else if (tag === "em" || tag === "i") out += wrap(inner(), "*");
      else if (tag === "del" || tag === "s") out += wrap(inner(), "~~");
      else if (tag === "code" || tag === "kbd" || tag === "samp") {
        const code = child.textContent;
        const ticks = code.includes("`") ? "``" : "`";
        out += `${ticks}${ticks.length > 1 ? " " : ""}${code}${ticks.length > 1 ? " " : ""}${ticks}`;
      } else if (tag === "img") {
        out += `![${(child.getAttribute("alt") || "").replace(/[[\]]/g, "")}](${abs(child.getAttribute("src") || "")})`;
      } else if (BLOCK.has(tag)) out += ` ${inlineTrim(block(child))} `;
      else if (!SKIP.has(tag)) out += inner();
    }
    return out;
  }
  const wrap = (s, mark) => {
    const t = s.trim();
    if (!t) return s;
    const lead = s.match(/^\s*/)[0];
    const trail = s.match(/\s*$/)[0];
    return `${lead}${mark}${t}${mark}${trail}`;
  };

  const BLOCK = new Set([
    "address",
    "article",
    "aside",
    "blockquote",
    "details",
    "dialog",
    "div",
    "dl",
    "dd",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hr",
    "li",
    "main",
    "nav",
    "ol",
    "p",
    "pre",
    "section",
    "summary",
    "table",
    "ul",
  ]);
  const SKIP = new Set([
    "script",
    "style",
    "noscript",
    "template",
    "button",
    "select",
    "svg",
    "canvas",
  ]);

  /** Markdown for a block-level element (and the blocks inside it). */
  function block(el) {
    const tag = el.tagName.toLowerCase();
    if (SKIP.has(tag)) return "";
    if (/^h[1-6]$/.test(tag))
      return `${"#".repeat(+tag[1])} ${inlineTrim(inline(el)).replaceAll(BR, " ")}`;
    if (tag === "hr") return "---";
    if (tag === "pre") {
      const code = el.textContent.replace(/\n$/, "");
      const lang =
        (el.querySelector("code")?.className.match(/language-([\w+-]+)/) ||
          [])[1] || "";
      const f = fence(code);
      return `${f}${lang}\n${code}\n${f}`;
    }
    if (tag === "ul" || tag === "ol") return list(el, tag === "ol");
    if (tag === "blockquote") {
      return blocks(el)
        .split("\n")
        .map((l) => (l ? `> ${l}` : ">"))
        .join("\n");
    }
    if (tag === "table") return table(el);
    return blocks(el);
  }

  /** The children of `el` as Markdown blocks separated by blank lines. */
  function blocks(el) {
    const parts = [];
    let run = document.createElement("span"); // consecutive inline children
    const flush = () => {
      const text = hardBreaks(inlineTrim(inline(run)));
      if (text) parts.push(text);
      run = document.createElement("span");
    };
    for (const child of [...el.childNodes]) {
      if (child.nodeType === 1 && BLOCK.has(child.tagName.toLowerCase())) {
        flush();
        const b = block(child);
        if (b.trim()) parts.push(b);
      } else {
        run.append(child.cloneNode(true));
      }
    }
    flush();
    return parts.join("\n\n");
  }

  function list(el, ordered) {
    let n = Number(el.getAttribute("start")) || 1;
    return [...el.children]
      .filter((li) => li.tagName === "LI")
      .map((li) => {
        const marker = ordered ? `${n++}. ` : "- ";
        const body = blocks(li).replace(/\n\n(?=- |\d+\. )/g, "\n");
        return marker + body.split("\n").join(`\n${" ".repeat(marker.length)}`);
      })
      .join("\n");
  }

  function table(el) {
    const rows = [...el.querySelectorAll("tr")].map((tr) =>
      [...tr.children].map((c) =>
        inlineTrim(inline(c)).replaceAll(BR, "<br>").replace(/\|/g, "\\|"),
      ),
    );
    if (!rows.length) return "";
    const width = Math.max(...rows.map((r) => r.length));
    const line = (r) =>
      `| ${Array.from({ length: width }, (_, i) => r[i] ?? "").join(" | ")} |`;
    return [
      line(rows[0]),
      `| ${Array(width).fill("---").join(" | ")} |`,
      ...rows.slice(1).map(line),
    ].join("\n");
  }

  /** The selection as Markdown, or a link to the page when nothing is selected. */
  function selectionMarkdown() {
    const sel = getSelection();
    if (!sel || sel.isCollapsed || !sel.toString().trim()) {
      return `[${document.title.replace(/[[\]]/g, "") || location.href}](${location.href})`;
    }
    const parts = [];
    for (let i = 0; i < sel.rangeCount; i++) {
      const range = sel.getRangeAt(i);
      const holder = document.createElement("div");
      holder.append(range.cloneContents());
      // A selection inside a code block keeps its fences.
      const start = range.commonAncestorContainer;
      const pre = (start.nodeType === 1 ? start : start.parentElement)?.closest(
        "pre",
      );
      if (pre && !holder.querySelector("pre")) {
        const p = document.createElement("pre");
        p.textContent = holder.textContent;
        holder.replaceChildren(p);
      }
      parts.push(blocks(holder));
    }
    return parts
      .join("\n\n")
      .replace(/\n{3,}/g, "\n\n")
      .trim();
  }

  function notice(text) {
    const n = document.createElement("div");
    n.popover = "manual";
    n.textContent = text;
    n.style.cssText =
      "all:initial;position:fixed;inset:auto 0 24px;margin:0 auto;width:max-content;max-width:90vw;" +
      "font:500 13px/1.3 system-ui,sans-serif;color:#fff;background:rgba(17,24,39,.9);padding:8px 14px;border-radius:8px";
    document.documentElement.append(n);
    n.showPopover();
    setTimeout(() => n.remove(), 1400);
  }

  function copy() {
    const text = selectionMarkdown();
    GM_setClipboard(text);
    notice(
      getSelection()?.isCollapsed === false
        ? "Copied as Markdown"
        : "Copied a Markdown link to this page",
    );
  }

  document.addEventListener(
    "keydown",
    (e) => {
      if (
        e.altKey &&
        e.shiftKey &&
        !e.ctrlKey &&
        !e.metaKey &&
        e.code === "KeyC"
      ) {
        e.preventDefault();
        e.stopPropagation();
        copy();
      }
    },
    true,
  );
  GM_registerMenuCommand("Copy as Markdown (Alt+Shift+C)", copy);
})();
