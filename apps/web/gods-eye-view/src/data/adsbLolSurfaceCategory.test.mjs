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
import { normalizeAdsbLolPointResponse } from './adsbLolFallback.js';
import {
  normalizeReadsbAircraft,
  openSkySnapshot,
} from '../sources/live/aircraft.js';
import { classifyAircraft, aircraftCategory } from './aircraftClass.js';

const NOW = 1_800_000_000;
const rows = ['C1', 'C2', 'C3', 'C4', 'C5'].map((category, i) => ({
  hex: `c0000${i + 1}`,
  flight: `OPS${i + 1}`,
  lat: 51.47,
  lon: -0.45 + i * 0.001,
  alt_baro: 'ground',
  gs: 3,
  seen_pos: 0,
  seen: 0,
  category,
}));

test('surface category parity: the adsb.lol fallback keeps C1-C5 for the Ground toggle', () => {
  const payload = normalizeAdsbLolPointResponse({ now: NOW * 1000, ac: rows });
  assert.deepEqual(
    payload.states.map((s) => s[17]),
    [16, 17, 18, 19, 20],
  );
  const { records } = openSkySnapshot(payload, { now: NOW * 1000 });
  for (const [i, row] of rows.entries()) {
    const direct = normalizeReadsbAircraft(row, NOW * 1000);
    const viaFallback = records.find((r) => r.id === row.hex);
    const a = classifyAircraft(direct);
    const b = classifyAircraft(viaFallback);
    assert.equal(b, a, `${row.category}: fallback ${b} vs direct ${a}`);
    assert.equal(aircraftCategory(b), 'ground', row.category);
  }
});
