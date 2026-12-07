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
import { stationIndex } from './usAqi.js';

test('a 4-hour-old PM10 does not knock out fresh PM2.5 before the spread check', () => {
  const now = Date.now();
  const r = stationIndex({
    values: { pm25: 60, pm10: 10 },
    valueTimes: { pm25: now, pm10: now - 4 * 3600_000 },
  });
  // Now: PM2.5 excluded as 'above-pm10', PM10 leads with AQI 9 (Good).
  assert.equal(r.aqi?.leading, 'pm25');
  assert.equal(r.aqi?.index, 154);
  assert.equal(r.excluded.pm10, 'too-old');
});

test('a PM2.5 left out as above PM10 does not set the three-hour cutoff', () => {
  const noon = Date.UTC(2026, 10, 25, 12);
  const r = stationIndex({
    values: { pm25: 250, pm10: 10, no2: 400 },
    valueTimes: {
      pm25: noon,
      pm10: noon - 3600_000,
      no2: noon - 3.5 * 3600_000,
    },
  });
  assert.equal(r.excluded.pm25, 'above-pm10');
  // NO2 is within three hours of PM10, the newest value kept.
  assert.deepEqual(r.used, { pm10: 10, no2: 400 });
  assert.deepEqual(r.aqi, { index: 122, leading: 'no2' });
});
