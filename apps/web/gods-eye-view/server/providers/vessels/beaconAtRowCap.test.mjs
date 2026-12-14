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

// A capped snapshot keeps a fresh distress beacon even when the cache holds as
// many fresh ships as the cap.
import test from 'node:test';
import assert from 'node:assert/strict';
import * as store from './ais-store.js';

let now = Date.parse('2032-01-01T00:00:00Z');
const position = (mmsi, lat) =>
  store.ingestAisStreamEnvelope({
    MessageType: 'PositionReport',
    Message: { PositionReport: { UserID: mmsi, Sog: 5, Cog: 1 } },
    MetaData: {
      MMSI: mmsi,
      latitude: lat,
      longitude: 4,
      time_utc: new Date(now).toISOString(),
    },
  });

test('fresh beacon at row cap', (t) => {
  now += store.AISSTREAM_STALE_MS + 60_000;
  t.mock.method(Date, 'now', () => now);
  for (let i = 0; i < 12000; i++) position(244000000 + i, 50 + i / 1e4);
  now += 1000;
  position(974123456, 51);
  assert.ok(store.aisStreamRows(12001).rows.some((r) => r.mmsi === '974123456'));
  const capped = store.aisStreamRows(12000).rows;
  assert.ok(capped.length <= 12000);
  assert.ok(
    capped.some((r) => r.mmsi === '974123456'),
    'beacon cut by the cap',
  );
});
