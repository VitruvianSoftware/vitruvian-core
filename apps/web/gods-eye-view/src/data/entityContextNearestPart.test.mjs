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
import { nearestRecordPoint } from './entityContext.js';
import { greatCircleKm as distanceKm } from '../geoDistance.js';

/** The nearest part as it was chosen before: a new point for every nearer part. */
function nearestPartBefore(here, record) {
  let at = null;
  let km = Infinity;
  for (const part of record.parts) {
    if (Math.abs(part.lat - here.lat) * 110 >= km) continue;
    const partKm = distanceKm(here, part);
    if (partKm < km) {
      at = { lat: part.lat, lon: part.lon };
      km = partKm;
    }
  }
  return { at, km };
}

test('a record of many parts is nearest at the same part, at the same distance, as before', () => {
  let seed = 5;
  const random = () =>
    (seed = (seed * 1664525 + 1013904223) % 4294967296) / 4294967296;
  for (let k = 0; k < 300; k++) {
    const parts = [];
    let lat = -60 + 120 * random();
    let lon = -180 + 360 * random();
    for (let i = 0; i < 2 + (k % 40); i++) {
      lat = Math.max(-85, Math.min(85, lat + (random() - 0.5) * 4));
      lon += (random() - 0.5) * 6;
      parts.push({ lat, lon });
    }
    const record = { key: `cable:${k}`, parts };
    const here = { lat: -70 + 140 * random(), lon: -180 + 360 * random() };
    const want = nearestPartBefore(here, record);
    const got = nearestRecordPoint(here, record);
    assert.ok(Object.is(got.km, want.km), `record ${k} km`);
    assert.deepEqual(
      got.at && { lat: got.at.lat, lon: got.at.lon },
      want.at,
      `record ${k} at`,
    );
  }
});

test('of two different parts equally near, the first met is the nearest', () => {
  const here = { lat: 10, lon: 20 };
  const record = {
    key: 'cable:tie',
    parts: [
      { lat: 10, lon: 23 },
      { lat: 10, lon: 21 },
      { lat: 10, lon: 19 },
    ],
  };
  const got = nearestRecordPoint(here, record);
  assert.deepEqual(got.at && { lat: got.at.lat, lon: got.at.lon }, {
    lat: 10,
    lon: 21,
  });
  assert.ok(Object.is(got.km, nearestPartBefore(here, record).km));
});
