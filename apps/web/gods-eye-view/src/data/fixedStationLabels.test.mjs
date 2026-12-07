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

// A "Fixed Station" type is a station and an "OffShore Structure" a platform,
// not a ship.
import test from 'node:test';
import assert from 'node:assert/strict';
import { nonVesselKind, isVessel, vesselCategory } from './vesselTypes.js';

test('fixed provider labels are stations, a platform supply vessel is not', () => {
  for (const [type, kind] of [
    ['Fixed Station', 'station'],
    ['OffShore Structure', 'platform'],
  ]) {
    const record = { type, mmsi: '366999710', destination: '' };
    assert.equal(nonVesselKind(record), kind, type);
    assert.equal(isVessel(record), false, type);
    assert.equal(vesselCategory(record), 'other', type);
  }
  const psv = { type: 'Platform Supply Vessel', mmsi: '366999711' };
  assert.equal(isVessel(psv), true);
  assert.equal(vesselCategory(psv), 'service');
});
