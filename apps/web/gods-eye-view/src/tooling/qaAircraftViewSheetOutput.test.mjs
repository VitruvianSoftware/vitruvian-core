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

import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import sharp from 'sharp';

const repo = fileURLToPath(new URL('../..', import.meta.url));

test('the QA rejects invalid subject names before creating its output', async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'qa-subject-'));
  try {
    const out = path.join(dir, 'qa', 'inner');
    await sharp({ create: { width: 8, height: 8, channels: 4, background: '#808080' } })
      .png()
      .toFile(path.join(dir, 'sheet.png'));
    fs.writeFileSync(
      path.join(dir, 'm.json'),
      JSON.stringify({
        image: 'sheet.png', cellPx: 4, columns: 2, rows: 2, ringStepDeg: 7.5,
        rings: Array(13).fill(1), subjects: { '../escaped': { first: 0 } },
      }),
    );
    const result = spawnSync(process.execPath, [
      '--permission', '--allow-fs-read=*', '--allow-addons',
      path.join(repo, 'scripts/qa-aircraft-view-sheet.mjs'),
      '--manifest', path.join(dir, 'm.json'), '--out', out, '--sizes', '4', '--zoom', '1',
    ], { encoding: 'utf8' });
    assert.notEqual(result.status, 0);
    assert.match(result.stderr, /subject name/);
    assert.equal(fs.existsSync(path.join(dir, 'qa', 'escaped.png')), false);
    assert.equal(fs.existsSync(out), false);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});
