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
 * A layer switched off lets go of what it handed detection: the vessels'
 * objects (their records kept until its memory is freed), the FIRMS pool,
 * Bike Share's stations and pool, and the rail pool with its trains' marker
 * positions. Each run is a process of its own, collected by hand
 * (src/testSupport/offDetection.child.mjs).
 */
import test from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { UNIT_TEST_NODE_FLAGS } from '../../scripts/run-unit-tests.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));

/**
 * A child's counts: the last line of its output that is a JSON object.
 * Fails with what it wrote when there is none (a child that wrote nothing,
 * or only its own logging).
 */
function countsOf(child) {
  const lines = `${child.stdout ?? ''}`.trim().split('\n');
  for (let i = lines.length - 1; i >= 0; i--)
    if (lines[i].startsWith('{')) return JSON.parse(lines[i]);
  assert.fail(
    `no counts from the child (status ${child.status}, signal ${child.signal})\nstdout:\n${child.stdout}\nstderr:\n${child.stderr}`,
  );
}

for (const layer of ['vessels', 'firms', 'bikeshare', 'rail'])
  test(`${layer} switched off: none of the objects it handed detection is alive`, () => {
    const child = spawnSync(
      process.execPath,
      [
        '--expose-gc',
        ...UNIT_TEST_NODE_FLAGS,
        path.join(here, '../testSupport/offDetection.child.mjs'),
        layer,
      ],
      {
        encoding: 'utf8',
        cwd: path.resolve(here, '../..'),
        // A child that hangs fails, not waits.
        timeout: 90_000,
        killSignal: 'SIGKILL',
      },
    );
    assert.equal(child.status, 0, child.stderr);
    const got = countsOf(child);
    assert.ok(got.made > 10, `${got.made} handed`);
    assert.equal(got.alive, 0, `${got.alive} of ${got.made} alive`);
  });
