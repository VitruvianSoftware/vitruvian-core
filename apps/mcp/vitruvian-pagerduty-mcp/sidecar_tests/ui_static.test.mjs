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

// app.js, index.html and styles.css are served by the Antigravity sidecar and
// embedded in `pdctl dashboard`. There is no browser here, so these checks
// read the files: the page must stay free of HTML injection sinks and its
// element ids must exist.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

const read = (name) =>
  readFileSync(
    new URL(`../plugin/sidecars/panel/${name}`, import.meta.url),
    "utf8",
  );

const appJs = read("app.js");
const indexHtml = read("index.html");
const stylesCss = read("styles.css");
const code = appJs.replace(/\/\/.*$/gm, "").replace(/\/\*[\s\S]*?\*\//g, "");

test("app.js has no HTML injection sinks", () => {
  for (const sink of [
    /\binnerHTML\b/,
    /\bouterHTML\b/,
    /\binsertAdjacentHTML\b/,
    /\bdocument\.write\b/,
    /\beval\s*\(/,
    /\bnew Function\b/,
    /\bsetAttribute\(\s*["']on/i,
    /\bsrcdoc\b/,
  ]) {
    assert.doesNotMatch(code, sink, String(sink));
  }
});

test("links are only followed for http(s) URLs", () => {
  assert.match(
    code,
    /url\.protocol === "https:" \|\| url\.protocol === "http:"/,
  );
  assert.match(code, /noopener noreferrer/);
});

test("every element id app.js looks up exists in index.html", () => {
  const wanted = new Set(
    [...code.matchAll(/\$\(\s*"([\w-]+)"\s*\)/g)].map((m) => m[1]),
  );
  for (const id of wanted) {
    if (id.startsWith("tab-")) continue;
    assert.match(indexHtml, new RegExp(`id="${id}"`), id);
  }
  for (const tab of ["incidents", "services", "oncall", "settings"]) {
    assert.match(indexHtml, new RegExp(`id="tab-${tab}"`), tab);
    assert.match(indexHtml, new RegExp(`data-tab="${tab}"`), tab);
  }
});

test("the page loads its own assets and tolerates a missing /preload.js", () => {
  assert.match(indexHtml, /href="\/styles\.css"/);
  assert.match(indexHtml, /src="\/app\.js"/);
  assert.match(code, /sidecar\?\.fetch/);
  assert.match(code, /capabilities\?\.watcher === true/);
});

test("agent-only controls start hidden", () => {
  assert.match(indexHtml, /id="watcher-controls"[^>]*\bhidden\b/);
  for (const label of ["Bind conversation", "Auto-Wake", "Wake Agent Now"]) {
    assert.ok(indexHtml.includes(label), label);
  }
  assert.match(stylesCss, /\[hidden\]\s*\{\s*display:\s*none\s*!important/);
});

test("the panel offers the documented incident actions and snooze lengths", () => {
  for (const text of [
    "Acknowledge",
    "Confirm resolve",
    "Add note",
    "Escalate / Reassign",
    "Investigate with Agent",
    "Auto-SRE",
    "No runbook",
  ]) {
    assert.ok(appJs.includes(text), text);
  }
  for (const label of ['"15m"', '"1h"', '"4h"', '"8h"']) {
    assert.ok(appJs.includes(label), label);
  }
});

test("source files carry the MIT licence", () => {
  for (const text of [appJs, indexHtml, stylesCss]) {
    assert.match(text.slice(0, 1200), /MIT|Permission is hereby granted/);
  }
});
