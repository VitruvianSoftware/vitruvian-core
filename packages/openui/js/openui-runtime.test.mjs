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
import { test } from "node:test";

import {
  asArray,
  asNumber,
  call,
  compileToHtml,
  escapeHtml,
  list,
  openuiLiteral,
  parseOpenUILang,
  renderNodeToHtml,
  renderOpenUIFragment,
  resolveDataPath,
} from "./openui-runtime.mjs";

test("parseOpenUILang resolves bindings, forward references and literals", () => {
  const parsed = parseOpenUILang(`
    # a comment
    root = Card([title, Kpi("Count", 3, "sub", "info", 50)])
    title = Header("Hi", "v1", "ok", "success") // trailing comment
  `);
  assert.deepEqual(parsed.order, ["root", "title"]);
  assert.deepEqual(parsed.root, {
    $component: "Card",
    args: [
      [
        { $component: "Header", args: ["Hi", "v1", "ok", "success"] },
        { $component: "Kpi", args: ["Count", 3, "sub", "info", 50] },
      ],
    ],
  });
});

test("parseOpenUILang reads escapes, booleans, null, negatives and concatenation", () => {
  const { root } = parseOpenUILang(
    String.raw`root = X("a\"b\\c\nd\te", true, false, null, -2.5, "x" + "y")`,
  );
  assert.deepEqual(root.args, ['a"b\\c\nd\te', true, false, null, -2.5, "xy"]);
});

test("parseOpenUILang takes a bare expression as root, survives empty input, and handles Query", () => {
  assert.equal(parseOpenUILang('Badge("hi")').root.$component, "Badge");
  assert.equal(parseOpenUILang("").root, null);
  assert.equal(parseOpenUILang(undefined).root, null);
  assert.deepEqual(
    parseOpenUILang('root = Query("sql", [], [1, 2])').root,
    [1, 2],
  );
  assert.deepEqual(parseOpenUILang('root = Query("sql", [])').root, {});
});

test("parseOpenUILang resolves dotted references from data", () => {
  const { root } = parseOpenUILang('root = Col("Month", data.rows.month)', {
    rows: [{ month: "Jan" }, { month: "Feb" }],
  });
  assert.deepEqual(root.args, ["Month", ["Jan", "Feb"]]);
});

test("resolveDataPath walks objects and plucks columns through arrays", () => {
  const ctx = {
    data: {
      rows: [
        { month: "Jan", n: 1 },
        { month: "Feb", n: 2 },
      ],
    },
    a: { b: { c: 7 } },
  };
  assert.equal(resolveDataPath(ctx, "a.b.c"), 7);
  assert.deepEqual(resolveDataPath(ctx, "data.rows.month"), ["Jan", "Feb"]);
  assert.deepEqual(resolveDataPath(ctx, "data.rows.n"), [1, 2]);
  assert.equal(resolveDataPath(ctx, "a.missing.c"), undefined);
  assert.equal(resolveDataPath(null, "a"), undefined);
});

test("renderNodeToHtml, renderOpenUIFragment and compileToHtml render components and escape XSS", () => {
  const dsl = [
    'root = Card([Header("Board", "v2"), Tabs([Tab("Main", Grid(4, [Kpi("Open", 3)]))]), Table([Col("PR", ["a#1", "b#2"])]), Stack([Split([Badge("beta", "info"), CodeBlock("x = 1")])]), BarChart(["Jan"], [Series("Hits", [5], "info")]), AlertItem("Warn", "Details", "1", "warning"), Checklist([CheckItem("Check", true, "ok")])])',
  ].join("\n");
  const fragment = renderOpenUIFragment(dsl, { includeDslTab: true });
  assert.match(fragment, /OpenUI Lang DSL/);
  assert.match(fragment, /__openuiSwitchTab/);

  const nodeHtml = renderNodeToHtml({
    $component: "TextContent",
    args: ["hello", "muted"],
  });
  assert.match(nodeHtml, /data-openui-component="TextContent"/);

  const html = compileToHtml(
    `root = Card([TextContent("<img src=x onerror=alert(1)> & 'q'")])`,
    { title: "<b>t</b>", footer: '"f"' },
  );
  assert.ok(!html.includes("<img src=x"), "raw markup leaked into the page");
  assert.ok(!html.includes("<b>t</b>"));
  assert.match(html, /&lt;img src=x onerror=alert\(1\)&gt; &amp; &#39;q&#39;/);
  assert.match(html, /<title>&lt;b&gt;t&lt;\/b&gt;<\/title>/);
  assert.match(html, /&quot;f&quot;/);
  assert.equal(escapeHtml(null), "");
});

test("openuiLiteral, call, list, asArray and asNumber format DSL helpers", () => {
  assert.equal(openuiLiteral(3), "3");
  assert.equal(openuiLiteral(-1.5), "-1.5");
  assert.equal(openuiLiteral(Number.NaN), '"NaN"');
  assert.equal(openuiLiteral(1e21), '"1e+21"');
  assert.equal(openuiLiteral(true), "true");
  assert.equal(openuiLiteral(null), "null");
  assert.equal(openuiLiteral(undefined), "null");
  assert.equal(openuiLiteral('a"b\\c\r\nd\te'), String.raw`"a\"b\\c\nd\te"`);
  assert.equal(call("Badge", ["ok", "success"]), 'Badge("ok", "success")');
  assert.equal(list([], "  "), "[]");
  assert.equal(list(["a", "b"], "  "), "[\n    a,\n    b\n  ]");
  assert.deepEqual(asArray([1]), [1]);
  assert.deepEqual(asArray("no"), []);
  assert.equal(asNumber("42"), 42);
  assert.equal(asNumber("bad"), 0);
});
