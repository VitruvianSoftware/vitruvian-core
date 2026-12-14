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

// The catalog's files are signed and hashed byte for byte: the source items and
// index.json here, and the copies the website serves. If the repo's formatter
// rewrote any of them, the published index would no longer verify, so each
// must be marked rules-lint-ignored in .gitattributes. Monorepo only: the
// mirror has no .gitattributes of the monorepo's.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const attributes = fs.readFileSync(
  path.join(here, "../../../.gitattributes"),
  "utf8",
);

const ignored = new Set(
  attributes
    .split("\n")
    .map((line) => line.trim().split(/\s+/))
    .filter(
      ([pattern, ...attrs]) =>
        pattern &&
        !pattern.startsWith("#") &&
        attrs.includes("rules-lint-ignored=true"),
    )
    .map(([pattern]) => pattern),
);

for (const pattern of [
  "catalog/userkit/items/**",
  "catalog/userkit/index.json",
  "apps/web/vitruviansoftware-dev/userkit/catalog/**",
]) {
  test(`the formatter leaves ${pattern} alone`, () => {
    assert.ok(
      ignored.has(pattern),
      `.gitattributes needs: ${pattern} rules-lint-ignored=true`,
    );
  });
}
