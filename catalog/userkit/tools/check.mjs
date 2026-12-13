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

// Checks every catalog item and that index.json is up to date.
//
//   node tools/check.mjs           check; exit 1 with what to change
//   node tools/check.mjs --write   also rewrite index.json from the items
//
// In the monorepo: bazel test //catalog/userkit:check_test, and
// bazel run //catalog/userkit:check -- --write.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { buildIndex, renderIndex, withTable } from "./catalog.mjs";

/** The catalog folder: $USERKIT_CATALOG_DIR, else the one this file is in. */
export function catalogRoot() {
  if (process.env.USERKIT_CATALOG_DIR) return process.env.USERKIT_CATALOG_DIR;
  // Under `bazel run`, write to the source tree, not the runfiles copy.
  const ws = process.env.BUILD_WORKSPACE_DIRECTORY;
  if (ws) return path.join(ws, "catalog/userkit");
  return path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
}

export function main(argv, root = catalogRoot()) {
  const write = argv.includes("--write");
  const { index, problems } = buildIndex(root);
  if (problems.length) {
    console.error(
      `${problems.length} problem(s) in the catalog:\n${problems.map((p) => `  - ${p}`).join("\n")}`,
    );
    return 1;
  }
  const files = [[path.join(root, "index.json"), renderIndex(index)]];
  const readmePath = path.join(root, "README.md");
  if (fs.existsSync(readmePath)) {
    const readme = withTable(fs.readFileSync(readmePath, "utf8"), index);
    if (readme === null) {
      console.error(
        "catalog: README.md has lost its BEGIN ITEMS / END ITEMS markers",
      );
      return 1;
    }
    files.push([readmePath, readme]);
  }
  const stale = files.filter(
    ([file, want]) =>
      (fs.existsSync(file) ? fs.readFileSync(file, "utf8") : "") !== want,
  );
  if (!stale.length) {
    console.log(
      `catalog: ${index.items.length} items, index.json and README.md are up to date`,
    );
    return 0;
  }
  if (write) {
    for (const [file, want] of stale) fs.writeFileSync(file, want);
    console.log(
      `catalog: ${index.items.length} items, rewrote ${stale.map(([f]) => path.basename(f)).join(" and ")}`,
    );
    return 0;
  }
  console.error(
    `catalog: ${stale.map(([f]) => path.basename(f)).join(" and ")} ${stale.length > 1 ? "do" : "does"} not match the items. Rewrite with\n` +
      "  node tools/check.mjs --write\n" +
      "or, in the monorepo, bazel run //catalog/userkit:check -- --write",
  );
  return 1;
}

if (
  import.meta.url === `file://${process.argv[1]}` ||
  process.argv[1]?.endsWith("/check.mjs")
) {
  process.exitCode = main(process.argv.slice(2));
}
