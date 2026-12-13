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

import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import {
  NAMESPACE,
  buildIndex,
  checkItem,
  outsideDocumentRules,
  parseHeader,
  renderIndex,
  styleSites,
  validMatch,
} from "../tools/catalog.mjs";
import { main as check } from "../tools/check.mjs";
import { publish } from "../tools/publish.mjs";
import { styleCss, varDefault } from "./harness.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const root = process.env.USERKIT_CATALOG_DIR || path.resolve(here, "..");

const SCRIPT = (extra = "", body = "console.log('hi');") => `// ==UserScript==
// @name         Hello
// @namespace    ${NAMESPACE}
// @version      1.0.0
// @description  Says hello.
// @author       Someone
// @license      MIT
// @match        https://example.com/*
// @grant        none
${extra}// ==/UserScript==
${body}
`;
const STYLE = (
  extra = "",
  body = '@-moz-document domain("example.com") { body { color: red; } }',
) => `/* ==UserStyle==
@name         Red
@namespace    ${NAMESPACE}
@version      1.0.0
@description  Makes it red.
@author       Someone
@license      MIT
${extra}==/UserStyle== */
${body}
`;

/** A temporary catalog with the given items: {id: {file: contents}}. */
function catalog(items) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "userkit-catalog-"));
  for (const [id, files] of Object.entries(items)) {
    fs.mkdirSync(path.join(dir, "items", id), { recursive: true });
    for (const [name, text] of Object.entries({
      "userkit.json": '{"tags": ["developer"]}',
      ...files,
    })) {
      if (text !== null)
        fs.writeFileSync(path.join(dir, "items", id, name), text);
    }
  }
  return dir;
}
const problemsOf = (files, id = "hello") =>
  checkItem(path.join(catalog({ [id]: files }), "items", id)).problems;

test("the real catalog passes and index.json is current", () => {
  const { problems } = buildIndex(root);
  assert.deepEqual(problems, []);
  assert.equal(check([], root), 0);
});

test("a well-formed script becomes an index entry", () => {
  const { item, problems } = checkItem(
    path.join(
      catalog({ hello: { "hello.user.js": SCRIPT() } }),
      "items",
      "hello",
    ),
  );
  assert.deepEqual(problems, []);
  assert.equal(item.kind, "script");
  assert.deepEqual(item.sites, [{ match: "https://example.com/*" }]);
  assert.equal(item.everywhere, false);
  assert.deepEqual(item.review, []);
  assert.match(item.sha256, /^[0-9a-f]{64}$/);
});

test("a script's reach and risky grants are labelled for review", () => {
  const { item } = checkItem(
    path.join(
      catalog({
        hello: {
          "hello.user.js": SCRIPT(
            "// @match        *://*/*\n// @grant        GM_xmlhttpRequest\n// @connect      api.example.com\n",
          ).replace("// @grant        none\n", ""),
        },
      }),
      "items",
      "hello",
    ),
  );
  assert.deepEqual(item.review, ["every site", "network"]);
});

for (const [what, files, expected] of [
  [
    "@require",
    { "hello.user.js": SCRIPT("// @require https://cdn.example.com/x.js\n") },
    /@require: load no outside code/,
  ],
  [
    "@include",
    { "hello.user.js": SCRIPT("// @include *\n") },
    /@include: say where it runs with @match/,
  ],
  [
    "@updateURL",
    { "hello.user.js": SCRIPT("// @updateURL https://x/y.user.js\n") },
    /@updateURL: leave it out/,
  ],
  [
    "an unknown header",
    { "hello.user.js": SCRIPT("// @antifeature tracking\n") },
    /@antifeature is not a header/,
  ],
  [
    "eval",
    { "hello.user.js": SCRIPT("", "eval('1')") },
    /runs code from a string/,
  ],
  [
    "string timers",
    { "hello.user.js": SCRIPT("", "setTimeout('x()', 1)") },
    /passes a string to setTimeout/,
  ],
  [
    "obfuscation",
    { "hello.user.js": SCRIPT("", `const s = "${"\\x41".repeat(10)}";`) },
    /long runs of escaped characters/,
  ],
  [
    "loading scripts",
    { "hello.user.js": SCRIPT("", "document.createElement('script')") },
    /loads more code at run time/,
  ],
  [
    "@connect *",
    {
      "hello.user.js": SCRIPT("// @connect *\n").replace(
        "@grant        none",
        "@grant        GM_xmlhttpRequest",
      ),
    },
    /@connect \*: name each host/,
  ],
  [
    "requests without @connect",
    {
      "hello.user.js": SCRIPT().replace(
        "@grant        none",
        "@grant        GM_xmlhttpRequest",
      ),
    },
    /names each host it talks to/,
  ],
  [
    "an unknown grant",
    {
      "hello.user.js": SCRIPT("// @grant GM_cookie\n").replace(
        "// @grant        none\n",
        "",
      ),
    },
    /@grant GM_cookie is not one/,
  ],
  [
    "no @match",
    { "hello.user.js": SCRIPT().replace(/\/\/ @match.*\n/, "") },
    /at least one @match/,
  ],
  [
    "a bad match pattern",
    {
      "hello.user.js": SCRIPT().replace("https://example.com/*", "example.com"),
    },
    /not a valid match pattern/,
  ],
  [
    "a licence not on the list",
    { "hello.user.js": SCRIPT().replace("MIT", "Proprietary") },
    /@license Proprietary is not one of/,
  ],
  [
    "another namespace",
    { "hello.user.js": SCRIPT().replace(NAMESPACE, "https://example.com") },
    /@namespace is https:\/\/vitruviansoftware.dev/,
  ],
  [
    "a bad version",
    { "hello.user.js": SCRIPT().replace("1.0.0", "1.0") },
    /@version 1.0 is not MAJOR.MINOR.PATCH/,
  ],
  [
    "a missing description",
    { "hello.user.js": SCRIPT().replace(/\/\/ @description.*\n/, "") },
    /@description is missing/,
  ],
  [
    "a long line",
    { "hello.user.js": SCRIPT("", `const x = "${"a".repeat(600)}";`) },
    /keep lines under 500/,
  ],
  [
    "a stray file",
    { "hello.user.js": SCRIPT(), "notes.txt": "x" },
    /notes.txt is not one of the files/,
  ],
  [
    "two code files",
    { "hello.user.js": SCRIPT(), "hello.user.css": STYLE() },
    /exactly one/,
  ],
  [
    "a misnamed code file",
    { "other.user.js": SCRIPT() },
    /name the code file hello.user.js/,
  ],
  [
    "no userkit.json",
    { "hello.user.js": SCRIPT(), "userkit.json": null },
    /needs a userkit.json/,
  ],
  [
    "an unknown tag",
    { "hello.user.js": SCRIPT(), "userkit.json": '{"tags": ["games"]}' },
    /tag "games" is not one of/,
  ],
  [
    "an unknown userkit.json field",
    {
      "hello.user.js": SCRIPT(),
      "userkit.json": '{"tags": ["video"], "price": 1}',
    },
    /"price" is not a known field/,
  ],
  [
    "a style's @import",
    { "hello.user.css": STYLE("", '@import url("x.css");') },
    /uses @import/,
  ],
  [
    "a style loading from the web",
    {
      "hello.user.css": STYLE(
        "",
        '@-moz-document domain("a.com") { body { background: url(https://t.example/p.gif); } }',
      ),
    },
    /loads a file from the web/,
  ],
  [
    "a style's preprocessor",
    { "hello.user.css": STYLE("@preprocessor stylus\n") },
    /only the default/,
  ],
  [
    "rules leaking out of @-moz-document",
    {
      "hello.user.css": STYLE(
        "",
        '@-moz-document domain("a.com") { a { color: red; } }\nbody { margin: 0; }',
      ),
    },
    /rules outside its @-moz-document/,
  ],
]) {
  test(`refuses ${what}`, () => {
    const problems = problemsOf(files);
    assert.ok(
      problems.some((p) => expected.test(p)),
      `expected ${expected} in:\n${problems.join("\n")}`,
    );
  });
}

test("an id must be a plain slug", () => {
  assert.ok(
    problemsOf({ "Bad_Id.user.js": SCRIPT() }, "Bad_Id").some((p) =>
      /lowercase letters/.test(p),
    ),
  );
});

test("two items cannot share a name", () => {
  const dir = catalog({
    one: { "one.user.js": SCRIPT() },
    two: { "two.user.js": SCRIPT() },
  });
  assert.ok(
    buildIndex(dir).problems.some((p) => /already used by one/.test(p)),
  );
});

test("styles: sites from @-moz-document, nesting allowed, everywhere without it", () => {
  assert.deepEqual(
    styleSites(
      '@-moz-document domain("a.com"), url-prefix("https://b.com/x"), regexp("https://c\\\\.com/.*") { }',
    ),
    [
      { domain: "a.com" },
      { urlPrefix: "https://b.com/x" },
      { regexp: "https://c\\.com/.*" },
    ],
  );
  assert.equal(
    outsideDocumentRules(
      '@-moz-document domain("a") { a{} @media (x) { b{} } }  ',
    ),
    "  ",
  );
  const { item } = checkItem(
    path.join(
      catalog({
        hello: { "hello.user.css": STYLE("", "body { color: red; }") },
      }),
      "items",
      "hello",
    ),
  );
  assert.equal(item.everywhere, true);
  assert.deepEqual(item.review, ["every site"]);
});

test("match patterns", () => {
  for (const ok of [
    "<all_urls>",
    "*://*/*",
    "https://*.example.com/path*",
    "file:///*",
    "http://localhost:8080/*",
  ])
    assert.ok(validMatch(ok), ok);
  for (const bad of [
    "example.com",
    "https://exa*mple.com/",
    "ftp://x/*",
    "https://example.com",
  ])
    assert.ok(!validMatch(bad), bad);
});

test("headers parse in order, and the index is deterministic", () => {
  assert.deepEqual(parseHeader(SCRIPT(), "script").slice(0, 2), [
    ["name", "Hello"],
    ["namespace", NAMESPACE],
  ]);
  const dir = catalog({
    b: { "b.user.js": SCRIPT().replace("Hello", "B") },
    a: { "a.user.js": SCRIPT().replace("Hello", "A") },
  });
  const one = renderIndex(buildIndex(dir).index);
  assert.equal(one, renderIndex(buildIndex(dir).index));
  assert.deepEqual(
    JSON.parse(one).items.map((i) => i.id),
    ["a", "b"],
  );
});

test("check.mjs keeps the README's item table in step", () => {
  const dir = catalog({ hello: { "hello.user.js": SCRIPT() } });
  fs.writeFileSync(
    path.join(dir, "README.md"),
    "# Catalog\n\n<!-- BEGIN ITEMS: generated by tools/check.mjs --write from index.json; do not edit by hand -->\nold\n<!-- END ITEMS -->\n\nMore.\n",
  );
  assert.equal(check(["--write"], dir), 0);
  const readme = fs.readFileSync(path.join(dir, "README.md"), "utf8");
  assert.match(
    readme,
    /\| \[Hello\]\(items\/hello\/\) \| Script \| Says hello\. \|\n<!-- END ITEMS -->\n\nMore\.\n$/,
  );
  assert.equal(check([], dir), 0);
  fs.writeFileSync(
    path.join(dir, "README.md"),
    readme.replace("Says hello.", "Says goodbye."),
  );
  assert.equal(check([], dir), 1);
});

test("check.mjs reports a stale index and --write fixes it", () => {
  const dir = catalog({ hello: { "hello.user.js": SCRIPT() } });
  assert.equal(check([], dir), 1);
  assert.equal(check(["--write"], dir), 0);
  assert.equal(check([], dir), 0);
});

test("publish writes the index and code files only, and drops removed items", () => {
  const dir = catalog({
    hello: { "hello.user.js": SCRIPT(), "test.mjs": "export default () => {}" },
  });
  check(["--write"], dir);
  const out = fs.mkdtempSync(path.join(os.tmpdir(), "userkit-site-"));
  fs.mkdirSync(path.join(out, "items", "gone"), { recursive: true });
  assert.equal(publish(dir, out), 1);
  assert.equal(
    fs.readFileSync(path.join(out, "index.json"), "utf8"),
    fs.readFileSync(path.join(dir, "index.json"), "utf8"),
  );
  assert.deepEqual(fs.readdirSync(path.join(out, "items")), ["hello"]);
  assert.deepEqual(fs.readdirSync(path.join(out, "items", "hello")), [
    "hello.user.js",
  ]);
  // A code file changed after the index was written is refused.
  fs.appendFileSync(
    path.join(dir, "items", "hello", "hello.user.js"),
    "// changed\n",
  );
  assert.throws(() => publish(dir, out), /index.json is out of date/);
});

test("the test harness applies options as Stylus does", () => {
  assert.deepEqual(
    varDefault('select size "Size" {"Small": "12px", "Large*": "18px"}'),
    ["size", "18px"],
  );
  assert.deepEqual(varDefault('color ring "Ring" #123456'), [
    "ring",
    "#123456",
  ]);
  assert.deepEqual(varDefault('checkbox on "On" 1'), ["on", "1"]);
  const css = styleCss(
    STYLE(
      '@var color ring "Ring" #123456\n',
      '@-moz-document domain("a") { a { color: var(--ring); } }',
    ),
    parseHeader(STYLE('@var color ring "Ring" #123456\n'), "style"),
  );
  assert.match(css, /^:root \{\n {2}--ring: #123456;\n\}/);
  assert.match(css, /a \{ color: var\(--ring\); \}/);
  assert.doesNotMatch(css, /@-moz-document/);
});
