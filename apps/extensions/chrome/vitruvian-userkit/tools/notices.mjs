#!/usr/bin/env node
// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

// Writes THIRD_PARTY_NOTICES.txt into a built extension: each upstream's own
// licence, then every package bundled into its production build with that
// package's licence text, as reported by the upstream's own pnpm.
//
//   node tools/notices.mjs --out <extension dir> --upstream Stylus=<built checkout> [...]
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

const LICENSE_FILES = /^(licen[cs]e|copying|notice)(\.(md|txt|markdown))?$/i;

function licenseText(dir) {
  if (!dir || !fs.existsSync(dir)) return "";
  const file = fs.readdirSync(dir).find((f) => LICENSE_FILES.test(f));
  return file ? fs.readFileSync(path.join(dir, file), "utf8").trim() : "";
}

function pnpmLicenses(checkout) {
  const pm = JSON.parse(
    fs.readFileSync(path.join(checkout, "package.json"), "utf8"),
  ).packageManager.split("+")[0];
  const json = execFileSync(
    "npx",
    ["--yes", pm, "licenses", "list", "--prod", "--json"],
    {
      cwd: checkout,
      encoding: "utf8",
      maxBuffer: 64 << 20,
    },
  );
  return Object.values(JSON.parse(json)).flat();
}

function main(argv) {
  let out;
  const upstreams = [];
  for (let i = 0; i < argv.length; i += 2) {
    if (argv[i] === "--out") out = argv[i + 1];
    else if (argv[i] === "--upstream") {
      const [name, dir] = argv[i + 1].split("=");
      upstreams.push({ name, dir });
    } else throw new Error(`unknown flag ${argv[i]}`);
  }
  if (!out || !upstreams.length)
    throw new Error("--out and at least one --upstream are required");

  const rule = "=".repeat(78);
  const parts = [
    "Vitruvian Userkit is distributed under the GNU General Public License, version 3",
    "(LICENSE). It is built from the unmodified source of the projects below; the",
    "complete corresponding source is at https://github.com/VitruvianSoftware/vitruvian-userkit.",
  ];
  for (const { name, dir } of upstreams) {
    const pkg = JSON.parse(
      fs.readFileSync(path.join(dir, "package.json"), "utf8"),
    );
    parts.push(
      "",
      rule,
      `${name} ${pkg.version} (${pkg.license || "see licence"})`,
      rule,
      "",
      licenseText(dir),
    );
    const deps = pnpmLicenses(dir).sort((a, b) => a.name.localeCompare(b.name));
    for (const dep of deps) {
      parts.push(
        "",
        "-".repeat(78),
        `${dep.name} ${[].concat(dep.versions || dep.version || []).join(", ")} — ${dep.license} (bundled by ${name})`,
        "-".repeat(78),
      );
      const text = []
        .concat(dep.paths || dep.path || [])
        .map(licenseText)
        .find(Boolean);
      parts.push(
        text || `Licence: ${dep.license}. ${dep.homepage || ""}`.trim(),
      );
    }
  }
  fs.writeFileSync(
    path.join(out, "THIRD_PARTY_NOTICES.txt"),
    parts.join("\n") + "\n",
  );
}

try {
  main(process.argv.slice(2));
} catch (err) {
  console.error(`notices: ${err.message}`);
  process.exit(1);
}
