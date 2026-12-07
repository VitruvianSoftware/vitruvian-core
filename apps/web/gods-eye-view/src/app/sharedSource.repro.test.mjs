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

import test from 'node:test';
import assert from 'node:assert/strict';
import { createApplicationRecentImagery } from './layers/recentImagery.js';
import { createRecentImagerySource } from '../layers/recentImagery/source.js';

function countTerminations(t) {
  const realWorker = globalThis.Worker;
  let terminated = 0;
  globalThis.Worker = class {
    postMessage({ id }) {
      setTimeout(() =>
        this.onmessage?.({ data: { id, ok: true, bytes: null, drawn: false } }),
      );
    }
    terminate() {
      terminated++;
    }
  };
  t.after(() => {
    globalThis.Worker = realWorker;
  });
  return () => terminated;
}

test('a source shared by two imagery layers survives the first teardown', async (t) => {
  const terminations = countTerminations(t);
  const source = createRecentImagerySource();
  const first = createApplicationRecentImagery({ source });
  const second = createApplicationRecentImagery({ source });
  const request = { tile: { x: 0, y: 0, z: 1 }, scenes: [] };
  await source.cog.tile(request);
  first.destroy();
  assert.equal(
    terminations(),
    0,
    'the first teardown terminated the shared worker',
  );
  assert.deepEqual(await source.cog.tile(request), {
    bytes: null,
    drawn: false,
  });
  second.destroy();
});

test('a source whose layers were all destroyed serves the next one', async (t) => {
  const terminations = countTerminations(t);
  const source = createRecentImagerySource();
  const first = createApplicationRecentImagery({ source });
  const request = { tile: { x: 0, y: 0, z: 1 }, scenes: [] };
  await source.cog.tile(request);
  first.destroy();
  assert.equal(terminations(), 1);
  const second = createApplicationRecentImagery({ source });
  assert.deepEqual(await source.cog.tile(request), {
    bytes: null,
    drawn: false,
  });
  second.destroy();
});
