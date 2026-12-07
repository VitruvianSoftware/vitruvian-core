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

import { test } from 'node:test';
import assert from 'node:assert/strict';
import * as Cesium from 'cesium';
import { bindFakeCesiumCamera } from '../../testSupport/fakeCameraPort.mjs';
import { fakeScenePorts } from '../../testSupport/fakeCesiumScene.mjs';
import { createApplicationAlpr } from '../../app/layers/alprCameras.js';
import { defaultSurface } from '../../data/surfaceServices.js';
import { normalizeAlprNode } from './records.js';
import { recordLoadedCounts, lastLoadedCounts } from '../../ui/contextLists.js';

const node = (id, lat, lon = -97.7431) => ({
  type: 'node',
  id,
  lat,
  lon,
  tags: {
    man_made: 'surveillance',
    'surveillance:type': 'ALPR',
    manufacturer: 'Flock Safety',
  },
});

test('zoomIn answer after a partial empty read keeps the saved ALPR count', async (t) => {
  const originals = {
    document: globalThis.document,
    window: globalThis.window,
    fetch: globalThis.fetch,
    now: Date.now,
  };
  globalThis.document = { addEventListener() {}, removeEventListener() {} };
  globalThis.window = new EventTarget();
  let now = originals.now();
  Date.now = () => now;
  globalThis.fetch = (url) =>
    String(url).includes('/api/terrain/heights')
      ? Promise.resolve(Response.json({ results: [] }))
      : Promise.reject(new Error('unexpected fetch ' + url));
  let box = { south: 30.26, west: -97.75, north: 30.28, east: -97.73 };
  const viewer = {
    creditDisplay: { addStaticCredit() {}, removeStaticCredit() {} },
    camera: {
      moveEnd: new Cesium.Event(),
      computeViewRectangle: () =>
        Cesium.Rectangle.fromDegrees(box.west, box.south, box.east, box.north),
    },
    scene: {
      canvas: { addEventListener() {}, removeEventListener() {} },
      globe: { ellipsoid: Cesium.Ellipsoid.WGS84 },
      postRender: new Cesium.Event(),
      pick: () => undefined,
    },
    trackedEntityChanged: new Cesium.Event(),
    entities: {},
  };
  const records = Array.from({ length: 50 }, (_, i) =>
    node(100 + i, 30.265 + i * 0.0002),
  ).map(normalizeAlprNode);
  const answers = [
    { records, stale: false, saturated: false },
    { records: [], stale: false, saturated: true, partial: true },
    { records: [], stale: false, saturated: false, zoomIn: true },
  ];
  let step = 0;
  const source = {
    label: 'Test',
    fetch: async () => answers[step],
    // Coverage of the cities fails: no city dots.
    coverage: async () => {
      throw new Error('coverage down');
    },
    detailZoom: () => null,
    destroy() {},
  };
  const layer = createApplicationAlpr({ surface: defaultSurface, source });
  const ports = fakeScenePorts(viewer);
  bindFakeCesiumCamera(viewer, ports);
  layer.init(viewer);
  layer.enable();
  t.after(() => {
    layer.destroy(viewer);
    Date.now = originals.now;
    for (const name of ['window', 'document', 'fetch']) {
      if (originals[name] === undefined) delete globalThis[name];
      else globalThis[name] = originals[name];
    }
    lastLoadedCounts.clear();
  });
  const record = () =>
    recordLoadedCounts(
      [{ id: 'alpr-cameras', enabled: true, stats: layer.getStats() }],
      () => true,
    );

  await layer.update();
  await new Promise((r) => setTimeout(r, 30));
  record();
  assert.equal(
    lastLoadedCounts.get('alpr-cameras')?.count,
    50,
    'full read saved',
  );

  now += 1000;
  step = 1;
  box = { south: 31.26, west: -96.75, north: 31.28, east: -96.73 };
  await layer.update();
  await new Promise((r) => setTimeout(r, 30));
  const s1 = layer.getStats();
  assert.equal(s1.partial, true);
  record();
  assert.equal(
    lastLoadedCounts.get('alpr-cameras')?.count,
    50,
    'partial empty keeps',
  );

  now += 1000;
  step = 2;
  box = { south: 32.26, west: -95.75, north: 32.28, east: -95.73 };
  await layer.update();
  await new Promise((r) => setTimeout(r, 30));
  const s2 = layer.getStats();
  console.log('zoom-in stats', {
    count: s2.count,
    status: s2.status,
    partial: s2.partial,
    lastUpdate: s2.lastUpdate,
    countNoun: s2.countNoun,
  });
  record();
  assert.equal(
    lastLoadedCounts.get('alpr-cameras')?.count,
    50,
    'zoom-in must not erase the saved count',
  );
});
