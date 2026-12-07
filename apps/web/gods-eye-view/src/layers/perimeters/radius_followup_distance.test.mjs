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
import { createAnalystEngine } from '../../data/analystEngine.js';
import {
  fireAt,
  harness,
  piece,
  snapshot,
} from '../../testSupport/perimeterLayerHarness.mjs';

const L = ['fire-perimeters'];
// Card on the drawn piece ~11 km east of the place; archive point ~2 km east.
const CARD = { lon: 0.099, lat: 0 };
const POINT = { lon: 0.018, lat: 0 };

test('a follow-up keeps the distance the radius query measured', async () => {
  const h = harness(() =>
    snapshot(
      [{ ...fireAt('ridge', CARD.lon, CARD.lat), analystPoint: POINT }],
      [piece('ridge', null, null, CARD)],
      { revision: 'r' },
    ),
  );
  await h.layer.update();
  const engine = createAnalystEngine({
    getRecords: () => h.layer.getAnalystQueryRecords(),
    getRecordFields: () => h.layer.getAnalystFields(),
    // The camera stands ~33 km east of the given place, so "from the place"
    // and "from the view centre" give different distances.
    getViewContext: () => ({ lat: 0, lon: 0.3, viewRadiusKm: 25 }),
  });
  const first = await engine.query({
    layers: L,
    scope: { kind: 'radius', km: 5, center: { lat: 0, lon: 0 } },
    sortBy: 'distance',
  });
  assert.equal(first.ok, true, JSON.stringify(first));
  assert.equal(first.count, 1);
  assert.equal(first.items[0].distanceKm, 2);
  const next = await engine.query({ followUp: true, sortBy: 'distance' });
  assert.equal(next.ok, true, JSON.stringify(next));
  assert.equal(next.items[0].distanceKm, 2);
  h.layer.destroy();
});
