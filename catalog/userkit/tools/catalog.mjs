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

// The Userkit catalog's rules and index, with no dependencies beyond Node, so
// the same checks run in the monorepo (bazel test //catalog/userkit/...) and in
// the catalog-userkit mirror (node tools/check.mjs).
//
// An item is a folder items/<id>/ holding one user script (<id>.user.js, run
// by Violentmonkey) or one user style (<id>.user.css, run by Stylus), its
// userkit.json, and optionally README.md, test.mjs and fixture files. Its name,
// description, version, author and licence come from the code's own header,
// so there is one place to change them.
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";

export const NAMESPACE = "https://vitruviansoftware.dev/userkit/catalog";
export const BASE_URL = "https://vitruviansoftware.dev/userkit/catalog/";
export const FORMAT = 1;

/** Licences an item may use: OSI-approved, so anyone may install, change and share it. */
export const LICENSES = [
  "MIT",
  "Apache-2.0",
  "BSD-2-Clause",
  "BSD-3-Clause",
  "ISC",
  "MPL-2.0",
  "GPL-3.0-or-later",
  "CC0-1.0",
  "Unlicense",
];

/** What an item is for, as shown in Userkit's Catalog tab. One to three per item. */
export const TAGS = [
  "accessibility",
  "appearance",
  "developer",
  "privacy",
  "productivity",
  "reading",
  "video",
  "writing",
];

/**
 * The GM_* grants a script may ask for. The value is the review label Userkit
 * shows before install, or null for a grant that needs no label.
 */
export const GRANTS = {
  none: null,
  GM_addStyle: null,
  GM_getValue: null,
  GM_setValue: null,
  GM_deleteValue: null,
  GM_listValues: null,
  GM_registerMenuCommand: null,
  GM_unregisterMenuCommand: null,
  GM_info: null,
  "GM.getValue": null,
  "GM.setValue": null,
  "GM.deleteValue": null,
  "GM.listValues": null,
  "GM.addStyle": null,
  "GM.registerMenuCommand": null,
  GM_setClipboard: "clipboard",
  "GM.setClipboard": "clipboard",
  GM_notification: "notifications",
  "GM.notification": "notifications",
  GM_openInTab: "opens tabs",
  "GM.openInTab": "opens tabs",
  GM_xmlhttpRequest: "network",
  "GM.xmlHttpRequest": "network",
  GM_download: "downloads",
  "GM.download": "downloads",
  unsafeWindow: "page access",
  "window.close": null,
  "window.focus": null,
  "window.onurlchange": null,
};

const ID = /^[a-z0-9]+(?:-[a-z0-9]+)*$/;
const VERSION = /^\d+\.\d+\.\d+$/;
const RUN_AT = [
  "document-start",
  "document-body",
  "document-end",
  "document-idle",
];
const MAX_BYTES = 64 * 1024;
const MAX_LINE = 500;
const OPTIONAL_FILES = new Set(["README.md", "test.mjs"]);
const FIXTURE = /^fixture[\w-]*\.(html|json|txt|webm|png|svg)$/;
const MAX_FIXTURE_BYTES = 256 * 1024;

// Script header keys and how many times each may appear. Anything not listed
// is refused, so a new kind of header gets a rule before it ships.
const SCRIPT_KEYS = {
  name: 1,
  namespace: 1,
  version: 1,
  description: 1,
  author: 1,
  license: 1,
  homepageURL: 1,
  supportURL: 1,
  icon: 1,
  match: Infinity,
  "exclude-match": Infinity,
  grant: Infinity,
  connect: Infinity,
  "run-at": 1,
  noframes: 1,
  "inject-into": 1,
};
const STYLE_KEYS = {
  name: 1,
  namespace: 1,
  version: 1,
  description: 1,
  author: 1,
  license: 1,
  homepageURL: 1,
  supportURL: 1,
  preprocessor: 1,
  var: Infinity,
};
// Header keys refused with a reason, because the catalog serves and updates
// every item itself and ships nothing it has not reviewed.
const REFUSED = {
  require: "load no outside code: put what the item needs in its own file",
  resource: "load no outside files: put what the item needs in its own file",
  include:
    "say where it runs with @match, which Userkit can show and match exactly",
  exclude: "use @exclude-match",
  updateURL:
    "leave it out: the catalog sets where updates come from when Userkit installs it",
  downloadURL:
    "leave it out: the catalog sets where updates come from when Userkit installs it",
  installURL: "leave it out: the catalog serves the item",
};

// ── Headers ─────────────────────────────────────────────────────────────────

/** The kind an item's code file says it is, from its name. */
export function kindOf(file) {
  if (file.endsWith(".user.js")) return "script";
  if (file.endsWith(".user.css")) return "style";
  return null;
}

/**
 * Reads a ==UserScript== or ==UserStyle== header into [key, value] pairs in
 * order. Returns null when there is no header.
 */
export function parseHeader(code, kind) {
  const block =
    kind === "script"
      ? code.match(
          /^[ \t]*\/\/[ \t]*==UserScript==[ \t]*\r?\n([\s\S]*?)^[ \t]*\/\/[ \t]*==\/UserScript==/m,
        )
      : code.match(
          /\/\*[ \t]*==UserStyle==[ \t]*\r?\n([\s\S]*?)==\/UserStyle==[ \t]*\*\//,
        );
  if (!block) return null;
  const entries = [];
  for (const raw of block[1].split(/\r?\n/)) {
    const line = kind === "script" ? raw.replace(/^[ \t]*\/\/[ \t]?/, "") : raw;
    const m = line.match(/^\s*@([\w.:-]+)(?:\s+(.*?))?\s*$/);
    if (m) entries.push([m[1], m[2] ?? ""]);
  }
  return entries;
}

/** The first value of `key` in a parsed header, or undefined. */
const first = (header, key) => header.find(([k]) => k === key)?.[1];
const all = (header, key) =>
  header.filter(([k]) => k === key).map(([, v]) => v);

// ── Where an item runs ──────────────────────────────────────────────────────

const ALL_URLS = new Set([
  "<all_urls>",
  "*://*/*",
  "http://*/*",
  "https://*/*",
]);

/** Checks one @match pattern against Chrome's match-pattern grammar. */
export function validMatch(pattern) {
  if (pattern === "<all_urls>") return true;
  const m = pattern.match(/^(\*|https?|file):\/\/([^/]*)(\/.*)$/);
  if (!m) return false;
  const [, scheme, host] = m;
  if (scheme === "file") return host === "";
  return (
    host === "*" || /^(\*\.)?[a-z0-9-]+(\.[a-z0-9-]+)*(:\d+)?$/i.test(host)
  );
}

/**
 * The sites a user style names in its @-moz-document rules, as
 * {domain|urlPrefix|url|regexp: value} entries, in order and without repeats.
 */
export function styleSites(code) {
  const sites = [];
  const seen = new Set();
  const preludes = code.matchAll(/@-moz-document\s+([^{]+)\{/g);
  for (const [, prelude] of preludes) {
    for (const [, fn, , value] of prelude.matchAll(
      /(domain|url-prefix|url|regexp)\(\s*(["'])((?:\\.|(?!\2).)*)\2\s*\)/g,
    )) {
      const key = { "url-prefix": "urlPrefix" }[fn] || fn;
      const id = `${key}:${value}`;
      if (!seen.has(id)) {
        seen.add(id);
        sites.push({
          [key]: key === "regexp" ? value.replace(/\\\\/g, "\\") : value,
        });
      }
    }
  }
  return sites;
}

/** The CSS that is not inside any @-moz-document block (comments already removed). */
export function outsideDocumentRules(css) {
  let out = "";
  let i = 0;
  for (;;) {
    const at = css.indexOf("@-moz-document", i);
    if (at < 0) return out + css.slice(i);
    out += css.slice(i, at);
    const open = css.indexOf("{", at);
    if (open < 0) return out;
    let depth = 1;
    let j = open + 1;
    for (; j < css.length && depth; j++) {
      if (css[j] === "{") depth++;
      else if (css[j] === "}") depth--;
    }
    i = j;
  }
}

// ── Checking one item ───────────────────────────────────────────────────────

/**
 * Checks the item in `dir` (a folder named for its id) and returns
 * {item, problems}: item is its index entry, or null when there are problems.
 * Each problem is one sentence that says what to change.
 */
export function checkItem(dir) {
  const id = path.basename(dir);
  const problems = [];
  const fail = (msg) => problems.push(`${id}: ${msg}`);
  if (!ID.test(id) || id.length > 40) {
    fail(
      "the folder name is the item's id: lowercase letters, digits and single hyphens, at most 40 characters",
    );
  }

  const files = fs.readdirSync(dir).sort();
  const code = files.filter((f) => kindOf(f));
  if (code.length !== 1) {
    fail(
      `needs exactly one ${id}.user.js or ${id}.user.css (found ${code.length ? code.join(", ") : "none"})`,
    );
    return { item: null, problems };
  }
  const [file] = code;
  const kind = kindOf(file);
  if (file !== `${id}.user.${kind === "script" ? "js" : "css"}`) {
    fail(
      `name the code file ${id}.user.${kind === "script" ? "js" : "css"}, after the folder`,
    );
  }
  for (const f of files) {
    if (
      f === file ||
      f === "userkit.json" ||
      OPTIONAL_FILES.has(f) ||
      FIXTURE.test(f)
    )
      continue;
    fail(
      `${f} is not one of the files an item may have (its code, userkit.json, README.md, test.mjs, fixture*.html|json|txt|webm|png|svg)`,
    );
  }
  for (const f of files.filter((x) => FIXTURE.test(x))) {
    const n = fs.statSync(path.join(dir, f)).size;
    if (n > MAX_FIXTURE_BYTES)
      fail(`${f} is ${n} bytes; keep test fixtures under ${MAX_FIXTURE_BYTES}`);
  }

  // userkit.json
  let meta = {};
  if (!files.includes("userkit.json")) {
    fail('needs a userkit.json, at least {"tags": ["..."]}');
  } else {
    try {
      meta = JSON.parse(
        fs.readFileSync(path.join(dir, "userkit.json"), "utf8"),
      );
    } catch (err) {
      fail(`userkit.json is not JSON: ${err.message}`);
    }
    for (const key of Object.keys(meta)) {
      if (!["tags", "try"].includes(key))
        fail(`userkit.json: "${key}" is not a known field (tags, try)`);
    }
    const tags = meta.tags;
    if (!Array.isArray(tags) || tags.length < 1 || tags.length > 3) {
      fail(`userkit.json: "tags" lists one to three of ${TAGS.join(", ")}`);
    } else {
      for (const t of tags)
        if (!TAGS.includes(t))
          fail(`userkit.json: tag "${t}" is not one of ${TAGS.join(", ")}`);
      if (new Set(tags).size !== tags.length)
        fail("userkit.json: a tag is listed twice");
    }
    if (meta.try !== undefined && !/^https:\/\/[^\s]+$/.test(meta.try)) {
      fail(
        'userkit.json: "try" is an https:// page where the item can be seen at work',
      );
    }
  }

  // The code itself
  const bytes = fs.readFileSync(path.join(dir, file));
  const text = bytes.toString("utf8");
  if (bytes.length > MAX_BYTES)
    fail(`${file} is ${bytes.length} bytes; the limit is ${MAX_BYTES}`);
  if (!text.endsWith("\n")) fail(`${file} does not end with a newline`);
  if (text.includes("\r")) fail(`${file} has Windows line endings; use \\n`);
  text.split("\n").forEach((line, i) => {
    if (line.length > MAX_LINE) {
      fail(
        `${file}:${i + 1} is ${line.length} characters long; keep lines under ${MAX_LINE} so the code can be read in review`,
      );
    }
  });

  const header = parseHeader(text, kind);
  if (!header) {
    fail(
      `${file} has no ${kind === "script" ? "// ==UserScript==" : "/* ==UserStyle=="} header`,
    );
    return { item: null, problems };
  }
  const allowed = kind === "script" ? SCRIPT_KEYS : STYLE_KEYS;
  const counts = {};
  for (const [key] of header) {
    counts[key] = (counts[key] || 0) + 1;
    if (REFUSED[key]) fail(`@${key}: ${REFUSED[key]}`);
    else if (!(key in allowed))
      fail(`@${key} is not a header the catalog accepts in a ${kind}`);
  }
  for (const [key, n] of Object.entries(counts)) {
    if (allowed[key] && n > allowed[key])
      fail(`@${key} appears ${n} times; once only`);
  }
  for (const key of [
    "name",
    "namespace",
    "version",
    "description",
    "author",
    "license",
  ]) {
    if (!first(header, key)) fail(`@${key} is missing`);
  }
  const name = first(header, "name") || "";
  const description = first(header, "description") || "";
  const version = first(header, "version") || "";
  const license = first(header, "license") || "";
  if (name.length > 60) fail("@name is longer than 60 characters");
  if (description.length > 200)
    fail("@description is longer than 200 characters");
  if (version && !VERSION.test(version))
    fail(`@version ${version} is not MAJOR.MINOR.PATCH`);
  if (license && !LICENSES.includes(license))
    fail(`@license ${license} is not one of ${LICENSES.join(", ")}`);
  if (first(header, "namespace") && first(header, "namespace") !== NAMESPACE) {
    fail(
      `@namespace is ${NAMESPACE} for every catalog item, so Userkit can tell catalog items apart`,
    );
  }
  for (const key of ["homepageURL", "supportURL"]) {
    const v = first(header, key);
    if (v && !/^https:\/\//.test(v)) fail(`@${key} is an https:// address`);
  }

  // Code a reviewer cannot read, or that loads code from elsewhere.
  if (kind === "script") {
    if (
      /\beval\s*\(|\bnew\s+Function\s*\(|\bFunction\s*\(\s*["'`]/.test(text)
    ) {
      fail("runs code from a string (eval or Function); write the code out");
    }
    if (/\bset(Timeout|Interval)\s*\(\s*["'`]/.test(text))
      fail("passes a string to setTimeout or setInterval; pass a function");
    if (/(\\x[0-9a-f]{2}){8}|(\\u[0-9a-f]{4}){8}/i.test(text))
      fail("has long runs of escaped characters; write text as text");
    if (
      /\bimport\s*\(|<script[^>]+src=|createElement\(\s*["']script["']\s*\)/i.test(
        text,
      )
    ) {
      fail(
        "loads more code at run time; put everything the script needs in its file",
      );
    }
  } else {
    if (/@import\b/.test(text))
      fail("uses @import; put the whole style in its file");
    if (/url\(\s*["']?\s*(https?:)?\/\//i.test(text)) {
      fail(
        "loads a file from the web with url(); use a data: URL so the style ships everything it needs and sends nothing out",
      );
    }
    const pre = first(header, "preprocessor");
    if (pre && pre !== "default")
      fail(
        "@preprocessor: only the default (none) is accepted, so the style is plain CSS a reviewer can read",
      );
  }

  // Where it runs, what it asks for.
  let sites = [];
  const grants = [];
  const review = new Set();
  let everywhere = false;
  if (kind === "script") {
    const matches = all(header, "match");
    if (!matches.length)
      fail("needs at least one @match saying which pages it runs on");
    for (const m of matches) {
      if (!validMatch(m))
        fail(`@match ${m} is not a valid match pattern (scheme://host/path)`);
      if (
        ALL_URLS.has(m) ||
        /^\*:\/\/\*\//.test(m) ||
        /^https?:\/\/\*\//.test(m)
      )
        everywhere = true;
    }
    for (const m of all(header, "exclude-match"))
      if (!validMatch(m))
        fail(`@exclude-match ${m} is not a valid match pattern`);
    sites = matches.map((match) => ({ match }));
    const excludes = all(header, "exclude-match").map((excludeMatch) => ({
      excludeMatch,
    }));
    sites.push(...excludes);
    const g = all(header, "grant");
    if (!g.length)
      fail("say what it uses with @grant (@grant none if nothing)");
    for (const grant of g) {
      if (!(grant in GRANTS))
        fail(
          `@grant ${grant} is not one the catalog accepts (${Object.keys(GRANTS).join(", ")})`,
        );
      else {
        grants.push(grant);
        if (GRANTS[grant]) review.add(GRANTS[grant]);
      }
    }
    if (grants.includes("none") && grants.length > 1)
      fail("@grant none cannot be combined with other grants");
    const connects = all(header, "connect");
    for (const c of connects) {
      if (c === "*" || c.includes("*"))
        fail(`@connect ${c}: name each host the script talks to`);
    }
    if (connects.length && !grants.some((x) => GRANTS[x] === "network")) {
      fail("@connect without GM_xmlhttpRequest does nothing; remove it");
    }
    if (grants.some((x) => GRANTS[x] === "network") && !connects.length) {
      fail(
        "a script that makes requests names each host it talks to with @connect",
      );
    }
    const runAt = first(header, "run-at");
    if (runAt && !RUN_AT.includes(runAt))
      fail(`@run-at ${runAt} is not one of ${RUN_AT.join(", ")}`);
    const into = first(header, "inject-into");
    if (into && !["page", "content", "auto"].includes(into))
      fail(`@inject-into ${into} is not page, content or auto`);
  } else {
    sites = styleSites(text);
    // Rules outside any @-moz-document apply everywhere.
    const outside = outsideDocumentRules(
      text.replace(/\/\*[\s\S]*?\*\//g, ""),
    ).trim();
    everywhere = !sites.length || outside.length > 0;
    if (sites.length && outside.length) {
      fail(
        "has rules outside its @-moz-document blocks, which would apply to every site; move them inside",
      );
    }
    for (const v of all(header, "var")) {
      if (
        !/^(text|color|checkbox|select|number|range)\s+[\w-]+\s+["']/.test(v)
      ) {
        fail(
          `@var ${v.split(/\s+/).slice(0, 2).join(" ")} is not one of the default preprocessor's: text, color, checkbox, select, number, range`,
        );
      }
    }
  }
  if (everywhere) review.add("every site");
  if (problems.length) return { item: null, problems };

  const sha256 = crypto.createHash("sha256").update(bytes).digest("hex");
  const item = {
    id,
    kind,
    name,
    description,
    version,
    author: first(header, "author"),
    license,
    tags: meta.tags,
    ...(meta.try ? { try: meta.try } : {}),
    ...(first(header, "homepageURL")
      ? { homepage: first(header, "homepageURL") }
      : {}),
    file: `items/${id}/${file}`,
    sha256,
    size: bytes.length,
    sites,
    everywhere,
    ...(kind === "script"
      ? { grants }
      : { options: all(header, "var").length }),
    review: [...review].sort(),
  };
  return { item, problems };
}

// ── The index ───────────────────────────────────────────────────────────────

/** Checks every item under `root`/items and returns {index, problems}. */
export function buildIndex(root) {
  const itemsDir = path.join(root, "items");
  const problems = [];
  const items = [];
  const names = new Map();
  for (const entry of fs
    .readdirSync(itemsDir, { withFileTypes: true })
    .sort((a, b) => a.name.localeCompare(b.name))) {
    if (!entry.isDirectory()) {
      if (!entry.name.startsWith("."))
        problems.push(
          `items/${entry.name}: only item folders belong in items/`,
        );
      continue;
    }
    const { item, problems: p } = checkItem(path.join(itemsDir, entry.name));
    problems.push(...p);
    if (!item) continue;
    const key = item.name.toLowerCase();
    if (names.has(key))
      problems.push(
        `${item.id}: @name "${item.name}" is already used by ${names.get(key)}`,
      );
    names.set(key, item.id);
    items.push(item);
  }
  return {
    index: { format: FORMAT, namespace: NAMESPACE, base: BASE_URL, items },
    problems,
  };
}

/** The bytes index.json should hold. Sorted and with no timestamp, so it only changes when an item does. */
export const renderIndex = (index) => `${JSON.stringify(index, null, 2)}\n`;

// ── The README's list of items ──────────────────────────────────────────────

const BEGIN =
  "<!-- BEGIN ITEMS: generated by tools/check.mjs --write from index.json; do not edit by hand -->";
const END = "<!-- END ITEMS -->";

/** The README's item table for `index`. */
export function renderTable(index) {
  const cell = (s) => s.replace(/\|/g, "\\|");
  const rows = index.items.map(
    (i) =>
      `| [${cell(i.name)}](items/${i.id}/) | ${i.kind === "script" ? "Script" : "Style"} | ${cell(i.description)} |`,
  );
  return (
    ["| Item | Kind | What it does |", "| --- | --- | --- |", ...rows].join(
      "\n",
    ) + "\n"
  );
}

/** `readme` with its item table replaced by the one for `index`; null when the markers are missing. */
export function withTable(readme, index) {
  const a = readme.indexOf(BEGIN);
  const b = readme.indexOf(END);
  if (a < 0 || b < a) return null;
  return `${readme.slice(0, a + BEGIN.length)}\n${renderTable(index)}${readme.slice(b)}`;
}
