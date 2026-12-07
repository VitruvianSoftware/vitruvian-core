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
import { HOUR, fake, loc, start } from './openAq.fixture.mjs';

test('large viewport progress: a stationary 7,000-station view keeps checking stations within its hourly share', async () => {
  let clock = start;
  const N = 7000;
  // Spread over the globe, away from the focus at 0,0 so no nearby pause applies.
  const raw = Array.from({ length: N }, (_, i) => ({
    id: i + 1,
    lon: -170 + ((i * 37) % 340) + 0.001 * (i % 97),
    lat: 10 + ((i * 13) % 50) + 0.001 * (i % 89),
  }));
  const { calls, fetchImpl } = fake({
    clock: () => clock,
    stations: () => raw.map((l) => loc(l.id, l.lon, l.lat, clock)),
  });
  const source = createOpenAqAcquisition({
    getKey: () => 'fixture',
    now: () => clock,
    fetchImpl,
  });
  const view = [-180, -90, 180, 90, 0, 0];
  // The stations shown at the end of each hour, and requests spent in it.
  const shownByHour = [];
  const requestsByHour = [];
  let nextReport = start + HOUR;
  let requestsAtReport = 0;
  let shown = 0;
  while (clock < start + 10 * HOUR) {
    if (clock >= nextReport) {
      shownByHour.push(shown);
      requestsByHour.push(calls.length - requestsAtReport);
      requestsAtReport = calls.length;
      nextReport += HOUR;
    }
    const snap = await source.getSnapshot({ view });
    shown = snap.readings.length;
    clock = Math.max(clock + 1000, (snap.retryAt ?? clock + 60_000) + 1);
  }
  // A view left open spends at most a quarter of the hourly budget (1800)...
  assert.ok(
    requestsByHour.every((count) => count <= 450),
    `requests by hour ${requestsByHour.join(' ')}`,
  );
  // ...and its far stations count as progress too: it shows more stations
  // each hour until its share only keeps them fresh, and then keeps them.
  const report = `shown by hour ${shownByHour.join(' ')} requests ${requestsByHour.join(' ')}`;
  for (let i = 1; i < shownByHour.length; i++)
    assert.ok(shownByHour[i] >= shownByHour[i - 1], report);
  assert.ok(shownByHour[3] > shownByHour[0], report);
  assert.ok(shownByHour.at(-1) >= 1500, report);
});
