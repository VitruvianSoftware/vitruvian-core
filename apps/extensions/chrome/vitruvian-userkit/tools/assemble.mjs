#!/usr/bin/env node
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

// Assembles Vitruvian Userkit from its tenants' built extensions.
//
//   node tools/assemble.mjs --out <dir> --version <x.y.z> --dist stylus=<dir> --dist vm=<dir> \
//     --design-system <packages/design-system/web/src, or vendor/design-system on the mirror> \
//     [--catalog-index <url> --catalog-key <base64>]   (tests only: a catalog signed with a test key)
//
// Every tenant is an unmodified upstream build. This script only places files
// and writes Userkit's own: the merged manifest, the service worker that hosts
// each tenant (host/sw-host.js), the shim at the top of each tenant page
// (host/page-shim.js), the merged, per-tenant-prefixed _locales, and the parts
// of the Vitruvian design system Userkit's own pages use (userkit/design-system/).
// It refuses to guess: a manifest key it has no rule for, or two tenants
// shipping the same file, stops the build.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const PKG = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

/** Manifest keys Userkit knows how to merge. A new upstream key must be given a rule here. */
const KNOWN_KEYS = new Set([
  "name",
  "version",
  "manifest_version",
  "description",
  "author",
  "homepage_url",
  "icons",
  "key",
  "default_locale",
  "minimum_chrome_version",
  "incognito",
  "background",
  "action",
  "options_ui",
  "permissions",
  "optional_permissions",
  "host_permissions",
  "optional_host_permissions",
  "commands",
  "content_scripts",
  "web_accessible_resources",
]);
/** Files every tenant ships that Userkit replaces with its own. */
const REPLACED = new Set(["manifest.json", "sw.js"]);

export function parseArgs(argv) {
  const args = { dist: {} };
  for (let i = 0; i < argv.length; i += 2) {
    const [flag, value] = [argv[i], argv[i + 1]];
    if (value === undefined) throw new Error(`${flag} needs a value`);
    if (flag === "--dist") {
      const [id, dir] = value.split("=");
      args.dist[id] = dir;
    } else if (flag === "--out" || flag === "--version") {
      args[flag.slice(2)] = value;
    } else if (flag === "--design-system") {
      args.designSystem = value;
    } else if (flag === "--catalog-index") {
      args.catalogIndex = value;
    } else if (flag === "--catalog-key") {
      args.catalogKey = value;
    } else {
      throw new Error(`unknown flag ${flag}`);
    }
  }
  if (!args.out || !args.version || !args.designSystem)
    throw new Error("--out, --version and --design-system are required");
  return args;
}

const readJson = (file) => JSON.parse(fs.readFileSync(file, "utf8"));
const writeFile = (file, data) => {
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, data);
};

function listFiles(dir, base = dir) {
  return fs.readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    const full = path.join(dir, e.name);
    return e.isDirectory()
      ? listFiles(full, base)
      : [path.relative(base, full).split(path.sep).join("/")];
  });
}

/** `__MSG_name__` in a tenant's manifest becomes `__MSG_<tenant>_name__`. */
export const prefixMessageRefs = (value, id) =>
  typeof value === "string"
    ? value.replace(/__MSG_(?!@@)(\w+)__/g, `__MSG_${id}_$1__`)
    : value;

/**
 * The tenant's service worker, run against its own global object by sw-host.js.
 * `with` sends the tenant's free identifiers (self, chrome, clients, ...) to that
 * object. `with` is only legal in sloppy code, so a strict tenant runs in a
 * strict function inside it: its identifiers still resolve through the `with`,
 * and `this`, `arguments` and undeclared assignments keep their strict meaning.
 */
export function wrapServiceWorker(id, source) {
  const strict =
    /^\s*(?:\/\*[\s\S]*?\*\/\s*|\/\/.*\n\s*)*(['"])use strict\1/.test(source);
  const body = strict ? `(function () {\n${source}\n}).call(this);` : source;
  return `__userkit.runTenant(${JSON.stringify(id)}, function (__ukGlobal) { with (__ukGlobal) {\n${body}\n} });\n`;
}

/** Puts Userkit's shim ahead of every script in a tenant page. */
export function injectShim(html, id) {
  const tags =
    '<script src="/userkit/config.js"></script>' +
    '<script src="/userkit/tenant-chrome.js"></script>' +
    `<script src="/userkit/page-shim.js" data-tenant="${id}"></script>`;
  const head = html.match(/<head[^>]*>/i);
  if (head) return html.replace(head[0], head[0] + tags);
  const firstTag = html.search(/<(script|link|meta|title|style|body)\b/i);
  return firstTag < 0
    ? tags + html
    : html.slice(0, firstTag) + tags + html.slice(firstTag);
}

// Permissions upstream tenants may keep in their MV3 manifests for rare
// enterprise-policy installs (Stylus keeps webRequestBlocking for CSP patching),
// which cause Chrome to log a manifest warning on every normal MV3 install.
const DROPPED_MV3_PERMISSIONS = new Set(["webRequestBlocking"]);

export function mergeManifests(tenants, { version, hostLocale }) {
  const commands = { _execute_action: {} };
  const union = (key) => [
    ...new Set(tenants.flatMap((t) => t.manifest[key] || [])),
  ];
  for (const t of tenants) {
    const unknown = Object.keys(t.manifest).filter((k) => !KNOWN_KEYS.has(k));
    if (unknown.length)
      throw new Error(
        `${t.id}: no merge rule for manifest key(s) ${unknown.join(", ")}`,
      );
    if (t.manifest.manifest_version !== 3)
      throw new Error(`${t.id}: not a Manifest V3 build`);
    for (const [name, cmd] of Object.entries(t.manifest.commands || {})) {
      if (name === "_execute_action") continue;
      commands[`${t.id}_${name}`] = {
        ...cmd,
        description: prefixMessageRefs(cmd.description, t.id),
      };
    }
  }
  const versions = tenants.map(
    (t) => parseFloat(t.manifest.minimum_chrome_version) || 0,
  );
  const manifest = {
    manifest_version: 3,
    name: "__MSG_extName__",
    short_name: "Userkit",
    version,
    description: "__MSG_extDescription__",
    homepage_url: "https://github.com/VitruvianSoftware/vitruvian-userkit",
    default_locale: hostLocale,
    minimum_chrome_version: String(Math.max(...versions)),
    icons: {
      16: "userkit/icons/16.png",
      32: "userkit/icons/32.png",
      48: "userkit/icons/48.png",
      128: "userkit/icons/128.png",
    },
    background: { service_worker: "sw.js" },
    action: {
      default_title: "__MSG_extName__",
      default_popup: "userkit/shell.html?view=popup",
      default_icon: { 16: "userkit/icons/16.png", 32: "userkit/icons/32.png" },
    },
    options_ui: {
      page: "userkit/shell.html?view=dashboard",
      open_in_tab: true,
    },
    permissions: union("permissions")
      .filter((p) => !DROPPED_MV3_PERMISSIONS.has(p))
      .sort(),
    host_permissions: union("host_permissions").sort(),
    commands,
    content_scripts: tenants.flatMap((t) => t.manifest.content_scripts || []),
    web_accessible_resources: tenants.flatMap(
      (t) => t.manifest.web_accessible_resources || [],
    ),
  };
  const optional = union("optional_permissions");
  if (optional.length) manifest.optional_permissions = optional.sort();
  const optionalHosts = union("optional_host_permissions");
  if (optionalHosts.length)
    manifest.optional_host_permissions = optionalHosts.sort();
  if (tenants.some((t) => t.manifest.incognito === "split"))
    manifest.incognito = "split";
  if (!manifest.web_accessible_resources.length)
    delete manifest.web_accessible_resources;
  if (!manifest.content_scripts.length) delete manifest.content_scripts;
  return manifest;
}

/** Each tenant's messages become `<tenant>_<name>`; Userkit's own keep their names. */
export function mergeLocales(sources) {
  const locales = {};
  for (const { prefix, dir } of sources) {
    if (!fs.existsSync(dir)) continue;
    for (const locale of fs.readdirSync(dir)) {
      const file = path.join(dir, locale, "messages.json");
      if (!fs.existsSync(file)) continue;
      const into = (locales[locale] ||= {});
      for (const [name, message] of Object.entries(readJson(file))) {
        const key = prefix + name;
        if (key.toLowerCase() in into)
          throw new Error(`locale ${locale}: message ${key} defined twice`);
        into[key.toLowerCase()] = message;
      }
    }
  }
  return locales;
}

/**
 * The design-system files Userkit's pages load: tokens.css, every file it
 * references (fonts, brand art), the brand mark the header shows and the
 * fonts' licence. Returns [path under the design system, contents] pairs.
 */
export function designSystemFiles(dir) {
  const read = (rel) => {
    const file = path.join(dir, rel);
    if (!fs.existsSync(file))
      throw new Error(`the design system at ${dir} has no ${rel}`);
    return fs.readFileSync(file);
  };
  const tokens = read("tokens.css");
  const referenced = [
    ...tokens
      .toString("utf8")
      .matchAll(/url\(\s*["']?\.\/([^"')]+)["']?\s*\)/g),
  ].map((m) => m[1]);
  const rels = [
    ...new Set([...referenced, "brand/vitruvian-mark.svg", "fonts/OFL.txt"]),
  ].sort();
  return [["tokens.css", tokens], ...rels.map((rel) => [rel, read(rel)])];
}

const DESIGN_SYSTEM_NOTICE = `Vitruvian design system
Copyright (c) 2026 VitruvianSoftware. MIT licence, as stated at the top of
tokens.css. tokens.css and brand/ come from packages/design-system/web/src
in https://github.com/VitruvianSoftware/vitruvian-core. The fonts
(IBM Plex Sans, JetBrains Mono) are under the SIL Open Font License 1.1, in
fonts/OFL.txt.
`;

export function assemble({
  out,
  version,
  dist,
  designSystem,
  catalogIndex,
  catalogKey,
}) {
  const spec = readJson(path.join(PKG, "tenants.json"));
  const hostDir = path.join(PKG, "host");
  const owner = new Map(); // output path -> who wrote it

  const place = (rel, data, who) => {
    if (owner.has(rel))
      throw new Error(`${rel} is shipped by both ${owner.get(rel)} and ${who}`);
    owner.set(rel, who);
    writeFile(path.join(out, rel), data);
  };

  fs.rmSync(out, { recursive: true, force: true });

  const tenants = spec.tenants.map((t, index) => {
    const dir = dist[t.id];
    if (!dir) throw new Error(`no --dist given for tenant ${t.id}`);
    const manifest = readJson(path.join(dir, "manifest.json"));
    delete manifest.key; // the upstream's Web Store identity is not Userkit's
    return { ...t, index, dir, manifest, pages: [] };
  });

  for (const t of tenants) {
    for (const rel of listFiles(t.dir)) {
      if (REPLACED.has(rel) || rel.startsWith("_locales/")) continue;
      let data = fs.readFileSync(path.join(t.dir, rel));
      if (rel.endsWith(".html")) {
        data = injectShim(data.toString("utf8"), t.id);
        t.pages.push("/" + rel);
      }
      place(rel, data, t.label);
    }
    const sw = fs.readFileSync(path.join(t.dir, "sw.js"), "utf8");
    place(
      `userkit/tenants/${t.id}-sw.js`,
      wrapServiceWorker(t.id, sw),
      "Userkit",
    );
  }

  for (const rel of listFiles(hostDir)) {
    if (rel.startsWith("_locales/")) continue;
    place(
      `userkit/${rel}`,
      fs.readFileSync(path.join(hostDir, rel)),
      "Userkit",
    );
  }

  if (!designSystem) throw new Error("no --design-system given");
  for (const [rel, data] of designSystemFiles(designSystem)) {
    place(`userkit/design-system/${rel}`, data, "the design system");
  }
  place(
    "userkit/design-system/NOTICE.txt",
    DESIGN_SYSTEM_NOTICE,
    "the design system",
  );

  // The catalog Userkit reads, and the key its index must be signed with.
  // The flags exist for tests, which serve a catalog signed with a test key.
  const catalog = {
    index: catalogIndex || spec.catalog.index,
    publicKey: catalogKey || spec.catalog.publicKey,
  };
  if (
    !/^https:\/\/|^http:\/\/(127\.0\.0\.1|localhost)[:/]/.test(catalog.index)
  ) {
    throw new Error(
      `the catalog index must be https:// (or a local test server), not ${catalog.index}`,
    );
  }
  if (Buffer.from(catalog.publicKey, "base64").length !== 32) {
    throw new Error(
      "the catalog public key must be 32 bytes in base64 (an Ed25519 public key)",
    );
  }

  const config = {
    badgeColor: spec.badgeColor,
    catalog,
    offscreenReasons: spec.offscreenReasons,
    tenants: tenants.map((t) => ({
      id: t.id,
      index: t.index,
      label: t.label,
      tab: t.tab,
      messages: t.messages,
      views: t.views,
      optionsUrl: t.optionsUrl,
      theme: t.theme,
      pages: t.pages,
      manifest: t.manifest,
    })),
  };
  place(
    "userkit/config.js",
    `(globalThis.__userkit ||= {}).config = ${JSON.stringify(config)};\n`,
    "Userkit",
  );

  const sw = [
    "/userkit/config.js",
    "/userkit/tenant-chrome.js",
    "/userkit/sw-host.js",
    ...tenants.map((t) => `/userkit/tenants/${t.id}-sw.js`),
  ];
  place(
    "sw.js",
    `// Generated by tools/assemble.mjs.\nimportScripts(${sw.map((s) => JSON.stringify(s)).join(", ")});\n`,
    "Userkit",
  );

  const locales = mergeLocales([
    { prefix: "", dir: path.join(hostDir, "_locales") },
    ...tenants.map((t) => ({
      prefix: `${t.id}_`,
      dir: path.join(t.dir, "_locales"),
    })),
  ]);
  for (const [locale, messages] of Object.entries(locales)) {
    place(
      `_locales/${locale}/messages.json`,
      JSON.stringify(messages),
      "Userkit",
    );
  }

  const manifest = mergeManifests(tenants, { version, hostLocale: "en" });
  place("manifest.json", JSON.stringify(manifest, null, 2) + "\n", "Userkit");
  return { manifest, files: owner.size };
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  try {
    const { manifest, files } = assemble(parseArgs(process.argv.slice(2)));
    console.log(`Vitruvian Userkit ${manifest.version}: ${files} files`);
  } catch (err) {
    console.error(`assemble: ${err.message}`);
    process.exit(1);
  }
}
