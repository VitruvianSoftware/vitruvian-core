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

// Userkit trusts the catalog signed with the key in tenants.json. That must be
// the key whose private half signs it: catalog/public-key.txt in vitruvian-core
// (catalog-publish signs the Userkit catalog with CATALOG_SIGNING_KEY). Run in
// the monorepo only; the mirror has no catalog/.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));

test("Userkit trusts the key that signs the catalog", () => {
  const spec = JSON.parse(
    fs.readFileSync(path.join(here, "../tenants.json"), "utf8"),
  );
  const key = fs
    .readFileSync(
      path.join(here, "../../../../../catalog/public-key.txt"),
      "utf8",
    )
    .trim();
  assert.equal(
    spec.catalog.publicKey,
    key,
    "tenants.json catalog.publicKey must equal catalog/public-key.txt",
  );
  assert.equal(
    spec.catalog.index,
    "https://vitruviansoftware.dev/userkit/catalog/index.json",
  );
});
