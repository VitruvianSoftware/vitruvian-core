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

// Reproduction: scripts/qa-aircraft-views.mjs launches Chromium with the
// sandbox and same-origin checks off for whatever --url it is given
// (docs/PR_REVIEW_SANDBOX.md: avoid --no-sandbox and --disable-web-security).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const repo = fileURLToPath(new URL('../..', import.meta.url));

test('Chromium launch protections: the view QA keeps sandbox and origin checks', () => {
  const source = fs.readFileSync(path.join(repo, 'scripts/qa-aircraft-views.mjs'), 'utf8');
  const launch = /puppeteer\.launch\(\{[\s\S]*?\}\);/.exec(source)?.[0] ?? '';
  assert.ok(launch, 'found the launch call');
  for (const flag of ['--disable-web-security', '--no-sandbox', '--disable-setuid-sandbox'])
    assert.ok(!launch.includes(`'${flag}'`), `launch passes ${flag}`);
});
