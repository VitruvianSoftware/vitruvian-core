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

// A detailed type that names a ship is not overruled by a broad platform or aid
// type.
import test from 'node:test';
import assert from 'node:assert/strict';
import { nonVesselKind, isVessel, vesselCategory } from './vesselTypes.js';
import { normalizeVesselObservation } from '../sources/live/vessels.js';

test('detailed ship versus broad platform or aid', () => {
  const row = normalizeVesselObservation({
    lat: 1,
    lon: 1,
    mmsi: 366999715,
    type_specific: 'Platform Supply Vessel',
    type: 'Platform',
  });
  assert.equal(row.typeBroad, 'Platform');
  assert.equal(nonVesselKind(row), null);
  assert.equal(vesselCategory(row), 'service');
  const tender = {
    type: 'Buoy Tender',
    typeBroad: 'Navigation Aid',
    mmsi: '366999716',
  };
  assert.equal(isVessel(tender), true);
  assert.equal(vesselCategory(tender), 'service');
  // Controls: an unplaced detailed type still falls back to the broad label,
  // and a station MMSI still wins.
  assert.equal(
    nonVesselKind({ type: 'Unknown', typeBroad: 'Platform', mmsi: '366999717' }),
    'platform',
  );
  assert.equal(
    nonVesselKind({ type: 'Platform Supply Vessel', mmsi: '002442234' }),
    'station',
  );
});
