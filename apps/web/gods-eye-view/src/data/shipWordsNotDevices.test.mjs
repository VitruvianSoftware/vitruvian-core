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

// Ship types that mention a helicopter or an aircraft stay vessels; aircraft
// type words without ship compounds, MMSI prefixes, or Message 9 altitude mark
// SAR aircraft, and only the MMSI makes a distress beacon.
import test from 'node:test';
import assert from 'node:assert/strict';
import { nonVesselKind, isVessel } from './vesselTypes.js';

test('ship descriptions containing device words stay vessels', () => {
  for (const type of [
    'Helicopter Support Vessel',
    'Helicopter Landing Vessel',
    'Aircraft Rescue Vessel',
  ]) {
    const record = { type, mmsi: '232001234' };
    assert.equal(nonVesselKind(record), null, type);
    assert.equal(isVessel(record), true, type);
  }
  // The MMSI prefixes still decide for real SAR aircraft and beacons.
  assert.equal(nonVesselKind({ mmsi: '111244100' }), 'aircraft');
  assert.equal(nonVesselKind({ mmsi: '974123456' }), 'beacon');
});
