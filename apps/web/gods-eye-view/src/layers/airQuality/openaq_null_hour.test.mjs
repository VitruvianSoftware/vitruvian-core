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

import assert from 'node:assert/strict';
import test from 'node:test';
import { normalizeOpenAqHours } from './openAq.js';

const H = 3600_000;
const station = {
  stationId: '7',
  name: 'S',
  lat: 1,
  lon: 1,
  sensors: [{ id: 1, parameter: 'PM2.5', units: 'µg/m³' }],
};
const row = (toMs, value) => ({
  value,
  period: {
    interval: '01:00:00',
    datetimeFrom: { utc: new Date(toMs - H).toISOString() },
    datetimeTo: { utc: new Date(toMs).toISOString() },
  },
  parameter: { name: 'pm25', units: 'µg/m³' },
  coverage: { percentCoverage: 100 },
  flagInfo: { hasFlags: false },
});

test('a null newest hour does not hide the valid hour before it', () => {
  const now = Date.now();
  const top = Math.floor(now / H) * H;
  for (const rows of [
    [row(top, null), row(top - H, 22)],
    [row(top - H, 22), row(top, null)],
  ]) {
    const out = normalizeOpenAqHours(station, station.sensors[0], rows, now);
    // Now: [] in both orders.
    assert.equal(out.length, 1);
    assert.equal(out[0].value, 22);
    assert.equal(out[0].periodEnd, new Date(top - H).toISOString());
  }
});
