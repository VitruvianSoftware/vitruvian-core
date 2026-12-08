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
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import * as React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  VITRUVIAN_A2UI_CATALOG_ID,
  VITRUVIAN_A2UI_COMPONENTS,
  VITRUVIAN_A2UI_VERSION,
  VitruvianA2uiSurface,
  resolveA2uiPath,
  resolveA2uiValue,
  validateCatalogComponent,
} from "../../dist/index.js";

const __dirname = dirname(fileURLToPath(import.meta.url));
const catalog = JSON.parse(
  readFileSync(join(__dirname, "catalog.json"), "utf8"),
);

const EXPECTED_COMPONENTS = [
  "VActionRow",
  "VBanner",
  "VCard",
  "VCode",
  "VColumn",
  "VKeyValue",
  "VMeter",
  "VMetric",
  "VRow",
  "VSegBar",
  "VStatus",
  "VTag",
  "VTerminal",
  "VText",
];

test("catalog.json defines canonical catalogId, a2uiVersion, and all 14 components", () => {
  assert.equal(
    catalog.catalogId,
    "https://vitruviansoftware.dev/a2ui/catalog/v1",
  );
  assert.equal(catalog.a2uiVersion, "0.9");
  assert.deepEqual(Object.keys(catalog.components).sort(), EXPECTED_COMPONENTS);

  for (const [name, spec] of Object.entries(catalog.components)) {
    assert.ok(
      spec.category === "layout" || spec.category === "trust",
      `${name} has valid category`,
    );
    assert.ok(Array.isArray(spec.requiredProps), `${name} requiredProps array`);
    assert.ok(Array.isArray(spec.optionalProps), `${name} optionalProps array`);
    assert.ok(spec.props && typeof spec.props === "object", `${name} props`);
    for (const propName of [...spec.requiredProps, ...spec.optionalProps]) {
      assert.ok(
        Object.prototype.hasOwnProperty.call(spec.props, propName),
        `${name}.props defines ${propName}`,
      );
    }
  }
});

test("exported registry matches catalog.json 1:1", () => {
  assert.equal(VITRUVIAN_A2UI_CATALOG_ID, catalog.catalogId);
  assert.equal(VITRUVIAN_A2UI_VERSION, catalog.a2uiVersion);
  assert.deepEqual(
    Object.keys(VITRUVIAN_A2UI_COMPONENTS).sort(),
    Object.keys(catalog.components).sort(),
  );

  for (const [name, schemaSpec] of Object.entries(catalog.components)) {
    const exported = VITRUVIAN_A2UI_COMPONENTS[name];
    assert.ok(exported, `Missing exported descriptor for ${name}`);
    assert.equal(exported.name, name);
    assert.equal(exported.category, schemaSpec.category);
    assert.deepEqual(
      [...exported.requiredProps],
      [...schemaSpec.requiredProps],
    );
    assert.deepEqual(
      [...exported.optionalProps],
      [...schemaSpec.optionalProps],
    );
  }
});

test("resolveA2uiPath and resolveA2uiValue handle JSON pointers, literals, and prototype guards", () => {
  const dataModel = {
    pr: {
      title: "Ship trust catalog",
      checks: [{ status: "ok" }, { status: "warn" }],
    },
    "a/b": { "c~d": "escaped" },
  };

  assert.equal(resolveA2uiPath("/", dataModel), dataModel);
  assert.equal(resolveA2uiPath("/pr/title", dataModel), "Ship trust catalog");
  assert.equal(resolveA2uiPath("/pr/checks/1/status", dataModel), "warn");
  assert.equal(resolveA2uiPath("/a~1b/c~0d", dataModel), "escaped");
  assert.equal(resolveA2uiPath("pr/title", dataModel), undefined);
  assert.equal(resolveA2uiPath("/pr/missing", dataModel), undefined);
  assert.equal(resolveA2uiPath("/pr/checks/99", dataModel), undefined);
  assert.equal(resolveA2uiPath("/__proto__/polluted", dataModel), undefined);
  assert.equal(resolveA2uiPath("/constructor/name", dataModel), undefined);
  assert.equal(resolveA2uiPath("/prototype", dataModel), undefined);

  assert.equal(
    resolveA2uiValue({ path: "/pr/title" }, dataModel),
    "Ship trust catalog",
  );
  assert.equal(
    resolveA2uiValue({ path: "/missing" }, dataModel, "fallback"),
    "fallback",
  );
  assert.equal(
    resolveA2uiValue({ literal: "explicit" }, dataModel),
    "explicit",
  );
  assert.equal(resolveA2uiValue("inline", dataModel), "inline");
});

test("validateCatalogComponent enforces strict allowlist and required props", () => {
  assert.equal(
    validateCatalogComponent({
      id: "s1",
      component: "VStatus",
      signal: "ok",
      text: "operational",
    }).valid,
    true,
  );

  const missingText = validateCatalogComponent({
    id: "s2",
    component: "VStatus",
    signal: "ok",
  });
  assert.equal(missingText.valid, false);
  assert.match(missingText.errors[0], /missing required prop "text"/);

  const unknown = validateCatalogComponent({
    id: "evil",
    component: "RawHtml",
    html: "<script>alert(1)</script>",
  });
  assert.equal(unknown.valid, false);
  assert.match(unknown.errors[0], /Unsupported A2UI component type/);
});

test("VitruvianA2uiSurface renders catalog components and fails closed on unknown types", () => {
  const html = renderToStaticMarkup(
    React.createElement(VitruvianA2uiSurface, {
      surface: {
        surfaceId: "test-surface",
        catalogId: VITRUVIAN_A2UI_CATALOG_ID,
        dataModel: {
          uptime: "99.98%",
          cpu: 0.62,
        },
        components: [
          {
            id: "root",
            component: "VColumn",
            children: [
              "card",
              "metric",
              "meter",
              "segbar",
              "tag",
              "banner",
              "kv",
              "code",
              "term",
              "actions",
              "unknown",
            ],
          },
          {
            id: "card",
            component: "VCard",
            kicker: "TRUST",
            title: "Node status",
            child: "status",
          },
          {
            id: "status",
            component: "VStatus",
            signal: "ok",
            text: "ready",
          },
          {
            id: "metric",
            component: "VMetric",
            label: "Uptime",
            value: { path: "/uptime" },
          },
          {
            id: "meter",
            component: "VMeter",
            value: { path: "/cpu" },
            tone: "warn",
          },
          {
            id: "segbar",
            component: "VSegBar",
            total: 4,
            filled: 2,
            warn: 1,
          },
          {
            id: "tag",
            component: "VTag",
            text: "VERIFIED",
            tone: "ok",
          },
          {
            id: "banner",
            component: "VBanner",
            tone: "info",
            label: "Policy",
            body: "Checked",
          },
          {
            id: "kv",
            component: "VKeyValue",
            items: [{ key: "Region", value: "us-west" }],
          },
          {
            id: "code",
            component: "VCode",
            code: "echo ok",
          },
          {
            id: "term",
            component: "VTerminal",
            lines: [{ kind: "cmd", text: "bazel test //..." }],
          },
          {
            id: "actions",
            component: "VActionRow",
            actions: [
              {
                label: "Approve",
                action: "approve",
                variant: "primary",
                confirmTap: true,
              },
            ],
          },
          {
            id: "unknown",
            component: "UnsafeScriptWidget",
            html: "<script>alert(1)</script>",
          },
        ],
      },
    }),
  );

  assert.match(html, /Node status/);
  assert.match(html, /99\.98%/);
  assert.match(html, /VERIFIED/);
  assert.match(html, /bazel test/);
  assert.match(html, /Approve/);
  assert.match(html, /Unsupported A2UI component type/);
  assert.equal(html.includes("<script>"), false);

  const badCatalogHtml = renderToStaticMarkup(
    React.createElement(VitruvianA2uiSurface, {
      surface: {
        surfaceId: "bad-cat",
        catalogId: "https://untrusted.example/catalog.json",
        components: [{ id: "root", component: "VText", text: "nope" }],
      },
    }),
  );
  assert.match(badCatalogHtml, /Unsupported A2UI catalog/);
  assert.equal(badCatalogHtml.includes("nope"), false);
});
