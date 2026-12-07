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
import { aircraftOverheadTest } from './inspectorOverhead.js';
import {
  describePlace,
  overheadAnchorAltitudeM,
  placeIdentity,
} from './placeCard.js';

const airport = {
  ident: 'SLLP',
  name: 'El Alto',
  lat: -16.5,
  lon: -68.19,
  elevationFt: 3000 / 0.3048,
};

test("an airport card's Overhead looks up from its field, not sea level", () => {
  const card = describePlace(placeIdentity({ airport }));
  assert.equal(card.altitudeM, null, 'the pin stays on the ground');
  assert.ok(Math.abs(overheadAnchorAltitudeM(card) - 3000) < 1e-6);
  // ~10 km north at 3,500 m: ~2.9 degrees up from the field.
  const plane = { lat: -16.5 + 10 / 111.2, lon: -68.19 };
  const overhead = aircraftOverheadTest({
    lat: card.lat,
    lon: card.lon,
    altitudeM: overheadAnchorAltitudeM(card),
  });
  assert.equal(overhead(plane, 3500, false), false);
});

test('an item with its own altitude keeps it; a bare spot reads sea level', () => {
  assert.equal(
    overheadAnchorAltitudeM({ altitudeM: 900, groundAltitudeM: 3000 }),
    900,
  );
  assert.equal(
    overheadAnchorAltitudeM(describePlace(placeIdentity({ lat: 1, lon: 2 }))),
    0,
  );
  assert.equal(overheadAnchorAltitudeM(null), 0);
});
