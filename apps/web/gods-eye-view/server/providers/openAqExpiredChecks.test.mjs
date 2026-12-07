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
import { createOpenAqAcquisition } from './openAq.js';
import { start, loc, fake } from './openAq.fixture.mjs';

test('expired viewport backlog: a due backlog keeps a progressive retry scheduled', async () => {
  let clock = start;
  const { fetchImpl, calls } = fake({
    clock: () => clock,
    stations: () =>
      Array.from({ length: 12 }, (_, i) => loc(i + 1, 20 + i * 0.1, 0, clock)),
  });
  const source = createOpenAqAcquisition({
    getKey: () => 'fixture',
    now: () => clock,
    fetchImpl,
  });
  const view = [10, -10, 30, 10, 20, 0];
  let snap;
  for (let i = 0; i < 6; i++) {
    snap = await source.getSnapshot({ view });
    if (!snap.partial) break;
    clock += 8001;
  }
  assert.equal(snap.partial, false);
  clock += 21 * 60_000;
  const before = calls.length;
  snap = await source.getSnapshot({ view });
  assert.ok(
    snap.retryAt !== null && snap.retryAt - clock <= 10_000,
    `refreshed ${calls.length - before} of 12 due; partial=${snap.partial} retryAt=${snap.retryAt === null ? null : snap.retryAt - clock}`,
  );
});
