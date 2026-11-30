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

test('failed station fairness: persistent failures at the four nearest stations do not starve healthy ones', async () => {
  let clock = start;
  const asked = [];
  const { fetchImpl } = fake({
    clock: () => clock,
    stations: () =>
      Array.from({ length: 6 }, (_, i) =>
        loc(i + 1, 20 + (i + 1) * 0.5, 0, clock),
      ),
    fail: (url) => {
      const m = url.pathname.match(/locations\/(\d+)\/latest/);
      if (m) asked.push(Number(m[1]));
      return m && Number(m[1]) <= 4 ? 500 : 0;
    },
  });
  const source = createOpenAqAcquisition({
    getKey: () => 'fixture',
    now: () => clock,
    fetchImpl,
  });
  const view = [10, -10, 30, 10, 20, 0];
  let snap,
    acquired = false;
  for (let i = 0; i < 8; i++) {
    let retryAt;
    try {
      snap = await source.getSnapshot({ view });
      acquired ||= snap.readings.length > 0;
      retryAt = snap.retryAt ?? clock + 60_000;
    } catch (e) {
      // Nothing acquired yet and every check failed: a retryable 503.
      if (e.status !== 503 || acquired) throw e;
      assert.ok(Number.isFinite(e.retryAt), `retryAt=${e.retryAt}`);
      retryAt = e.retryAt;
    }
    clock = Math.max(clock + 1000, retryAt + 1);
  }
  assert.ok(
    snap.readings.length >= 2,
    `readings ${snap.readings.length}; stations asked: ${asked.join(',')}`,
  );
});
