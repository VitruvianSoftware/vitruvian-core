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

// Monorepo-only (excluded from the pulumi-library export).
//
// Runs the standalone mirror's release build, with the repo's own TypeScript:
//   npm run build -w foundation-network -w foundation-project-factory \
//     && npm run build --workspaces --if-present      (every package: `tsc`)
//   npm run lint                                       (root: `tsc --noEmit`)
// The mirror compiles every package with whatever TypeScript the monorepo pins,
// so a TypeScript bump that breaks any package's tsconfig breaks the mirror's
// release (PagerDuty #285: TS 6 rejected moduleResolution=node10). Nothing in
// the monorepo compiled these packages, so nothing caught it before export.

import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const tsDir = path.resolve("packages/pulumi/library/ts");
const tmp = process.env.TEST_TMPDIR ?? fs.mkdtempSync("/tmp/tsc-all-");
const ws = path.join(tmp, "ws");
fs.rmSync(ws, { recursive: true, force: true });
fs.mkdirSync(ws, { recursive: true });

// Copy sources (real files, so tsc writes dist/ into the scratch tree only).
fs.copyFileSync(
  path.join(tsDir, "tsconfig.json"),
  path.join(ws, "tsconfig.json"),
);
const packages = fs
  .readdirSync(path.join(tsDir, "packages"), { withFileTypes: true })
  .filter(
    (e) =>
      e.isDirectory() &&
      fs.existsSync(path.join(tsDir, "packages", e.name, "package.json")),
  )
  .map((e) => e.name)
  .sort();
for (const p of packages) {
  const src = path.join(tsDir, "packages", p);
  const dst = path.join(ws, "packages", p);
  fs.mkdirSync(dst, { recursive: true });
  for (const f of ["package.json", "tsconfig.json"]) {
    if (fs.existsSync(path.join(src, f)))
      fs.copyFileSync(path.join(src, f), path.join(dst, f));
  }
  if (fs.existsSync(path.join(src, "src"))) {
    fs.cpSync(path.join(src, "src"), path.join(dst, "src"), {
      recursive: true,
      dereference: true,
    });
  }
}

// node_modules: the meta-package's linked deps, plus npm-workspace-style links
// for the foundation-* packages (what `npm install` does in the mirror).
const linkDir = (from, to) => {
  fs.mkdirSync(path.dirname(to), { recursive: true });
  fs.symlinkSync(fs.realpathSync(from), to, "dir");
};
const nm = path.join(tsDir, "node_modules");
for (const entry of fs.readdirSync(nm)) {
  if (entry.startsWith(".")) continue;
  if (entry.startsWith("@")) {
    for (const sub of fs.readdirSync(path.join(nm, entry))) {
      linkDir(
        path.join(nm, entry, sub),
        path.join(ws, "node_modules", entry, sub),
      );
    }
  } else {
    linkDir(path.join(nm, entry), path.join(ws, "node_modules", entry));
  }
}
for (const p of packages) {
  const pkgJson = JSON.parse(
    fs.readFileSync(path.join(ws, "packages", p, "package.json"), "utf8"),
  );
  fs.mkdirSync(path.join(ws, "node_modules", "@vitruviansoftware"), {
    recursive: true,
  });
  fs.symlinkSync(
    path.join(ws, "packages", p),
    path.join(ws, "node_modules", pkgJson.name),
    "dir",
  );
  // Per-package deps the meta-package does not carry (e.g. @pulumi/command).
  const pkgNm = path.join(tsDir, "packages", p, "node_modules");
  if (fs.existsSync(pkgNm)) {
    for (const entry of fs.readdirSync(pkgNm)) {
      if (entry.startsWith(".")) continue;
      const subs = entry.startsWith("@")
        ? fs
            .readdirSync(path.join(pkgNm, entry))
            .map((s) => path.join(entry, s))
        : [entry];
      for (const rel of subs) {
        const to = path.join(ws, "packages", p, "node_modules", rel);
        if (!fs.existsSync(to)) linkDir(path.join(pkgNm, rel), to);
      }
    }
  }
}

const tsc = path.join(ws, "node_modules", "typescript", "bin", "tsc");
const version = spawnSync(process.execPath, [tsc, "--version"], {
  encoding: "utf8",
}).stdout.trim();
console.log(`# ${version}; ${packages.length} packages`);

// Same order as `npm run build`: network and project-factory first. Only
// bootstrap (on project-factory) and cb-private-pool (on network) import
// another package, so the rest compile in parallel once those two are built.
const first = ["network", "project-factory"];
const rest = packages.filter((p) => !first.includes(p));
const order = [...first, ...rest];

const tscRun = (cwd, args) =>
  new Promise((resolve) => {
    const child = spawn(process.execPath, [tsc, ...args], { cwd });
    let output = "";
    child.stdout.setEncoding("utf8");
    child.stderr.setEncoding("utf8");
    child.stdout.on("data", (d) => (output += d));
    child.stderr.on("data", (d) => (output += d));
    child.on("error", (e) => resolve({ ok: false, output: `${output}${e}\n` }));
    child.on("close", (code) => resolve({ ok: code === 0, output }));
  });

const results = new Map();
const compile = async (p) => {
  results.set(p, await tscRun(path.join(ws, "packages", p), []));
};
const pool = async (items, size, fn) => {
  const queue = [...items];
  const worker = async () => {
    while (queue.length > 0) await fn(queue.shift());
  };
  await Promise.all(Array.from({ length: size }, worker));
};

// Stage 1: the packages others depend on. Stage 2: everything else, bounded.
// Stage 3: the root type check, which reads every package.
await Promise.all(first.map(compile));
await pool(rest, Math.max(1, Math.min(os.cpus().length, 6)), compile);
const rootLabel = "root: tsc --noEmit (npm run lint)";
const rootResult = await tscRun(ws, ["--noEmit"]);

const failures = [];
const report = (label, r) => {
  if (r.ok) {
    console.log(`ok   ${label}`);
  } else {
    failures.push(label);
    console.log(`FAIL ${label}\n${r.output}`);
  }
};
for (const p of order)
  report(`@vitruviansoftware/foundation-${p}: tsc`, results.get(p));
report(rootLabel, rootResult);

if (failures.length > 0) {
  console.error(
    `\n${failures.length} tsc run(s) failed: ${failures.join(", ")}`,
  );
  process.exit(1);
}
