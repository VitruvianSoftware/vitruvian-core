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

// What vitruviansoftware.dev serves for the catalog must be what Userkit will
// accept: index.json signed by the key in catalog/public-key.txt, and every
// item file matching the sha256 the index gives for it. catalog-publish
// writes the site copy after a catalog change merges, so the site may lag
// the source; this checks that the copy is whole, not that it is current.
import assert from "node:assert/strict";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const SITE = path.join(
  here,
  "../../../apps/web/vitruviansoftware-dev/userkit/catalog",
);
const PUBLIC_KEY = path.join(here, "../../public-key.txt");

/** A Node key object for a raw 32-byte Ed25519 public key in base64. */
function publicKey(b64) {
  const x = Buffer.from(b64.trim(), "base64").toString("base64url");
  return crypto.createPublicKey({
    key: { kty: "OKP", crv: "Ed25519", x },
    format: "jwk",
  });
}

/** The problems with the catalog served from `dir`, checked with `key`. */
export function siteProblems(dir, key) {
  const problems = [];
  const index = fs.readFileSync(path.join(dir, "index.json"));
  const sigFile = path.join(dir, "index.json.sig");
  if (!fs.existsSync(sigFile)) return ["index.json.sig is missing"];
  const sig = Buffer.from(fs.readFileSync(sigFile, "utf8").trim(), "base64");
  if (!crypto.verify(null, index, key, sig))
    problems.push("index.json.sig does not verify with catalog/public-key.txt");
  const { items } = JSON.parse(index);
  const listed = new Set();
  for (const item of items) {
    listed.add(item.id);
    const file = path.join(dir, item.file);
    if (!fs.existsSync(file)) {
      problems.push(`${item.file} is listed but not served`);
      continue;
    }
    const sum = crypto
      .createHash("sha256")
      .update(fs.readFileSync(file))
      .digest("hex");
    if (sum !== item.sha256)
      problems.push(`${item.file} does not match its sha256 in index.json`);
  }
  const itemsDir = path.join(dir, "items");
  for (const id of fs.existsSync(itemsDir) ? fs.readdirSync(itemsDir) : []) {
    if (!listed.has(id))
      problems.push(`items/${id} is served but not in index.json`);
  }
  return problems;
}

test("the website's copy of the catalog is signed and whole", (t) => {
  if (!fs.existsSync(path.join(SITE, "index.json"))) {
    t.skip(
      "not published yet: catalog-publish writes it after the catalog first merges",
    );
    return;
  }
  assert.deepEqual(
    siteProblems(SITE, publicKey(fs.readFileSync(PUBLIC_KEY, "utf8"))),
    [],
  );
});

test("the check catches a bad signature, a changed file and a stray item", () => {
  const { publicKey: pub, privateKey } = crypto.generateKeyPairSync("ed25519");
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "userkit-site-"));
  fs.mkdirSync(path.join(dir, "items/a"), { recursive: true });
  fs.writeFileSync(path.join(dir, "items/a/a.user.js"), "// a\n");
  const sha256 = crypto.createHash("sha256").update("// a\n").digest("hex");
  const index = Buffer.from(
    JSON.stringify({ items: [{ id: "a", file: "items/a/a.user.js", sha256 }] }),
  );
  fs.writeFileSync(path.join(dir, "index.json"), index);
  fs.writeFileSync(
    path.join(dir, "index.json.sig"),
    `${crypto.sign(null, index, privateKey).toString("base64")}\n`,
  );
  assert.deepEqual(siteProblems(dir, pub), []);

  fs.writeFileSync(path.join(dir, "items/a/a.user.js"), "// changed\n");
  assert.deepEqual(siteProblems(dir, pub), [
    "items/a/a.user.js does not match its sha256 in index.json",
  ]);
  fs.writeFileSync(path.join(dir, "items/a/a.user.js"), "// a\n");

  fs.mkdirSync(path.join(dir, "items/b"));
  assert.deepEqual(siteProblems(dir, pub), [
    "items/b is served but not in index.json",
  ]);
  fs.rmdirSync(path.join(dir, "items/b"));

  fs.writeFileSync(
    path.join(dir, "index.json"),
    Buffer.concat([index, Buffer.from(" ")]),
  );
  assert.deepEqual(siteProblems(dir, pub), [
    "index.json.sig does not verify with catalog/public-key.txt",
  ]);
  assert.deepEqual(
    siteProblems(dir, crypto.generateKeyPairSync("ed25519").publicKey).length,
    1,
    "another key is refused",
  );
});
