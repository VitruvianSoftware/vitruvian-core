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

// Writes what vitruviansoftware.dev serves for the catalog into --out:
// index.json (byte for byte, so its signature verifies) and each item's code
// file at the path the index names. Item folders the index no longer lists are
// removed, so a deleted item stops being served.
//
// catalog-publish runs it, then signs index.json with //catalog:sign:
//   bazel run //catalog/userkit:publish -- --out apps/web/vitruviansoftware-dev/userkit/catalog
//
// Nothing else is copied: an item's tests, fixtures and README stay in the source.
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { buildIndex, renderIndex } from "./catalog.mjs";
import { catalogRoot } from "./check.mjs";

export function publish(root, out) {
  const { index, problems } = buildIndex(root);
  if (problems.length)
    throw new Error(
      `the catalog has problems; run tools/check.mjs:\n${problems.join("\n")}`,
    );
  const bytes = fs.readFileSync(path.join(root, "index.json"), "utf8");
  if (bytes !== renderIndex(index))
    throw new Error("index.json is out of date; run tools/check.mjs --write");

  fs.mkdirSync(path.join(out, "items"), { recursive: true });
  const keep = new Set(index.items.map((i) => i.id));
  for (const dir of fs.readdirSync(path.join(out, "items"))) {
    if (!keep.has(dir))
      fs.rmSync(path.join(out, "items", dir), { recursive: true, force: true });
  }
  for (const item of index.items) {
    const data = fs.readFileSync(path.join(root, item.file));
    const sum = crypto.createHash("sha256").update(data).digest("hex");
    if (sum !== item.sha256)
      throw new Error(`${item.file} does not match its sha256 in index.json`);
    const dest = path.join(out, item.file);
    fs.rmSync(path.dirname(dest), { recursive: true, force: true });
    fs.mkdirSync(path.dirname(dest), { recursive: true });
    fs.writeFileSync(dest, data);
  }
  fs.writeFileSync(path.join(out, "index.json"), bytes);
  return index.items.length;
}

if (process.argv[1]?.endsWith("/publish.mjs")) {
  const i = process.argv.indexOf("--out");
  const arg = i > 0 ? process.argv[i + 1] : undefined;
  if (!arg) {
    console.error("usage: publish.mjs --out <dir>");
    process.exit(2);
  }
  const ws = process.env.BUILD_WORKSPACE_DIRECTORY;
  const out = path.isAbsolute(arg) ? arg : path.join(ws || process.cwd(), arg);
  const n = publish(catalogRoot(), out);
  console.log(`publish: wrote index.json and ${n} item file(s) to ${out}`);
}
