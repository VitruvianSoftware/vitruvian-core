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
import { resolveDeicticArgs } from '../../voice/deixis.js';
import {
  fireAt,
  harness,
  piece,
  snapshot,
} from '../../testSupport/perimeterLayerHarness.mjs';

const WEST = { lon: -120.25, lat: 36.05 }; // analystPoint, ~36 km west
const EAST = { lon: -119.85, lat: 36.05 }; // drawn piece and card anchor

const load = async () => {
  const h = harness(() =>
    snapshot(
      [{ ...fireAt('ridge', EAST.lon, EAST.lat), analystPoint: WEST }],
      [piece('ridge', null, null, EAST)],
      { revision: 'east' },
    ),
  );
  await h.layer.update();
  return h;
};
const engineOver = (layer) =>
  createAnalystEngine({
    getRecords: () => layer.getAnalystQueryRecords(),
    getRecordFields: () => layer.getAnalystFields(),
    getViewContext: () => ({ ...EAST, viewRadiusKm: 25 }),
  });
const L = ['fire-perimeters'];

test('pointer on the drawn fire counts it', async () => {
  const h = await load();
  const pointer = {
    fresh: true,
    lat: EAST.lat,
    lon: EAST.lon,
    radiusKm: 15,
    entity: null,
  };
  const { args, error } = resolveDeicticArgs(
    'analyst_query',
    { layers: L, scope: { kind: 'pointer' } },
    { pointer },
  );
  assert.equal(error, null);
  const view = await engineOver(h.layer).query({
    layers: L,
    scope: { kind: 'view' },
  });
  const pointed = await engineOver(h.layer).query(args);
  assert.equal(view.count, 1, 'view');
  assert.equal(pointed.count, 1, 'pointer');
  h.layer.destroy();
});
