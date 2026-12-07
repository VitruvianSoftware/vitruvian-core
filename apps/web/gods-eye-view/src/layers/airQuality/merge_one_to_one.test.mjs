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
import { mergeObservations } from './merge.js';

const at = (provider, id, lon) => ({
  provider,
  id,
  stationId: id,
  lat: 0,
  lon,
  observedMs: Date.now(),
  assessment: { label: 'Good' },
});
const m = (metres) => metres / 111_320;

test('a direct station suppresses only its own aggregator copy, not a second monitor 120 m away', () => {
  const kept = mergeObservations(
    [
      {
        provider: 'national',
        direct: true,
        readings: [at('national', 'direct', 0)],
      },
      {
        provider: 'openaq',
        direct: false,
        readings: [at('openaq', 'copy', m(5)), at('openaq', 'other', m(120))],
      },
    ],
    { view: 'PM2.5' },
  );
  // Now: only 'direct' survives.
  assert.deepEqual(kept.map((r) => r.id).sort(), ['direct', 'other']);
});
