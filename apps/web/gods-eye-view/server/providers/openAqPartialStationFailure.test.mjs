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

test('mixed pass cadence: one failing station does not mark fresh progress as stale cached data', async () => {
  const clock = start;
  const { fetchImpl } = fake({
    clock: () => clock,
    stations: () =>
      Array.from({ length: 6 }, (_, i) =>
        loc(i + 1, 20 + (i + 1) * 0.5, 0, clock),
      ),
    fail: (url) => (/locations\/1\/latest/.test(url.pathname) ? 500 : 0),
  });
  const source = createOpenAqAcquisition({
    getKey: () => 'fixture',
    now: () => clock,
    fetchImpl,
  });
  const snap = await source.getSnapshot({ view: [10, -10, 30, 10, 20, 0] });
  assert.equal(snap.readings.length, 3);
  assert.equal(snap.partial, true);
  assert.equal(
    snap.stale,
    false,
    `stale=${snap.stale} failureStatus=${snap.failureStatus} retry in ${snap.retryAt - clock} ms`,
  );
  assert.ok(
    snap.retryAt - clock <= 10_000,
    `retry in ${snap.retryAt - clock} ms`,
  );
});

test('a lone failing station neither marks fresh readings stale nor delays healthy rechecks', async () => {
  let clock = start;
  const checks = new Map();
  const { fetchImpl } = fake({
    clock: () => clock,
    stations: () =>
      Array.from({ length: 6 }, (_, i) =>
        loc(i + 1, 20 + (i + 1) * 0.1, 0, start),
      ),
    fail: (url) => {
      const id = url.pathname.match(/locations\/(\d+)\/latest/)?.[1];
      if (id) checks.set(id, [...(checks.get(id) ?? []), clock]);
      return id === '1' ? 500 : 0;
    },
  });
  const source = createOpenAqAcquisition({
    getKey: () => 'fixture',
    now: () => clock,
    fetchImpl,
  });
  const stale = [];
  while (clock - start < 30 * 60_000) {
    const snap = await source.getSnapshot({ view: [10, -10, 30, 10, 20, 0] });
    if (snap.stale)
      stale.push(`t+${(clock - start) / 1000}s readings=${snap.readings.length}`);
    // The browser asks again at retryAt, and at least once a minute.
    clock = Math.max(
      clock + 1000,
      Math.min(snap.retryAt ?? Infinity, clock + 60_000),
    );
  }
  assert.deepEqual(stale, []);
  for (const [id, times] of checks) {
    if (id === '1') continue;
    const gaps = times.slice(1).map((at, i) => at - times[i]);
    assert.ok(gaps.length, `station ${id} was not rechecked`);
    assert.ok(
      Math.max(...gaps) <= 21 * 60_000,
      `station ${id} rechecked after ${Math.max(...gaps) / 1000} s`,
    );
  }
});
