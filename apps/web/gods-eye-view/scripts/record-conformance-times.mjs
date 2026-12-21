#!/usr/bin/env node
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

/**
 * Write `src/render/conformance/checkTimes.json` from conformance reports:
 * each check's time, in milliseconds, which `qa:conformance -- --shard`
 * deals the checks out by. Record from CI's reports, whose runners the
 * shares are balanced for: download the browser-gate-conformance artifacts
 * of a run and pass their `conformance.json` files.
 *
 *   node scripts/record-conformance-times.mjs <conformance.json>...
 */
import { readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
export const CHECK_TIMES = path.join(
  ROOT,
  'src/render/conformance/checkTimes.json',
);

/** One check-to-ms object from reports' `times`, keyed in sorted order. */
export function mergeTimes(reports) {
  const times = {};
  for (const report of reports) Object.assign(times, report.times ?? {});
  return Object.fromEntries(
    Object.keys(times)
      .sort()
      .map((id) => [id, Math.round(times[id])]),
  );
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const files = process.argv.slice(2);
  if (!files.length) throw new Error('pass the conformance.json reports');
  const times = mergeTimes(
    files.map((file) => JSON.parse(readFileSync(file, 'utf8'))),
  );
  writeFileSync(CHECK_TIMES, `${JSON.stringify(times, null, 2)}\n`);
  console.log(
    `wrote ${path.relative(ROOT, CHECK_TIMES)}: ${Object.keys(times).length} checks`,
  );
}
