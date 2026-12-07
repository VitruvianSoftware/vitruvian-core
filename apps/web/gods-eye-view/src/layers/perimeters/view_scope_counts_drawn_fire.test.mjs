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
import { viewSummaryForLayer } from '../../data/entityContext.js';
import {
  fireAt,
  harness,
  piece,
  snapshot,
} from '../../testSupport/perimeterLayerHarness.mjs';

const WEST = { lon: -120.25, lat: 36.05 }; // analystPoint, ~36 km west
const EAST = { lon: -119.85, lat: 36.05 }; // drawn piece and card anchor

test('in view counts the drawn fire; an area counts the fixed point', async () => {
  const h = harness(() =>
    snapshot(
      [{ ...fireAt('ridge', EAST.lon, EAST.lat), analystPoint: WEST }],
      [piece('ridge', null, null, EAST)],
      { revision: 'east' },
    ),
  );
  await h.layer.update();
  const layer = {
    id: 'fire-perimeters',
    name: 'Fire Perimeters',
    enabled: true,
    module: h.layer,
  };
  const dataManager = {
    layers: new Map([['fire-perimeters', layer]]),
    isEnabled: () => true,
  };
  const summary = viewSummaryForLayer(
    dataManager,
    layer,
    { west: -119.95, south: 36, east: -119.75, north: 36.1 },
    EAST,
  );
  assert.equal(summary?.count, 1, 'Context counts the drawn fire');
  const engine = createAnalystEngine({
    getRecords: () => h.layer.getAnalystQueryRecords(),
    getRecordFields: () => h.layer.getAnalystFields(),
    // A small box around the fixed point.
    resolveRegionRing: async () => ({
      name: 'West',
      ring: [
        [WEST.lon - 0.02, WEST.lat - 0.02],
        [WEST.lon + 0.02, WEST.lat - 0.02],
        [WEST.lon + 0.02, WEST.lat + 0.02],
        [WEST.lon - 0.02, WEST.lat + 0.02],
      ],
    }),
    getViewContext: () => ({ ...EAST, viewRadiusKm: 25 }),
  });
  for (const scope of [undefined, { kind: 'view' }]) {
    const result = await engine.query({
      layers: ['fire-perimeters'],
      ...(scope ? { scope } : {}),
    });
    assert.equal(result.ok, true);
    assert.equal(
      result.count,
      1,
      `scope ${JSON.stringify(scope)} counts the drawn fire`,
    );
  }
  const west = await engine.query({
    layers: ['fire-perimeters'],
    scope: { kind: 'region', name: 'West' },
  });
  assert.equal(west.count, 1, 'an area: fixed point');
  h.layer.destroy();
});
