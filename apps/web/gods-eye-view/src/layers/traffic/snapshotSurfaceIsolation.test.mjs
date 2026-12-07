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
import * as Cesium from 'cesium';
import { createState } from './state.js';
import { createModel } from './model.js';
import { createFlow } from './flow.js';
import { prepareRoadSurfaces } from './surface.js';
import { toLonLatH } from '../../geo/ellipsoid.js';
import { surfaceViewer } from '../../testSupport/fakeSceneSurface.mjs';
import '../../render/cesium/camera.js';

const records = () => [
  {
    type: 'primary',
    oneway: 1,
    coordinates: [
      [-105.0, 39.74],
      [-104.998, 39.741],
    ],
  },
];

async function run(reuse) {
  const scene = {
    globe: { show: true, tilesLoaded: false, getHeight: () => undefined },
    canvas: { clientWidth: 800, clientHeight: 600 },
  };
  const viewer = surfaceViewer(scene);
  const state = createState({ services: {} });
  Object.assign(state, {
    _enabled: true,
    _liveMode: false,
    _loadGeneration: 1,
    _roadSource: 'OpenStreetMap',
    _viewer: viewer,
    _viewHeightEstimate: 750,
    _activeFetchAbort: new AbortController(),
    _flowStatusPromise: Promise.resolve(),
    _warmFlowGeneration: 1,
    _warmFlow: Promise.resolve([]),
  });
  const selected = [];
  const parts = {
    rendering: {
      visibleRoadsForAltitude: (roads) => roads,
      renderRoadsForAltitude() {},
      removeHeatLines() {},
      rebuildHeatLines() {},
    },
  };
  const ground = { cachedGroundFloor: () => null };
  const ctx = {
    state,
    services: {
      credits: { registerDynamicCredit() {} },
      ground,
      render: { holdContinuousRender() {}, releaseContinuousRender() {} },
    },
    parts,
    source: {},
  };
  parts.model = createModel(ctx);
  const allocate = parts.model.allocateRoadDotBudgets;
  parts.model.allocateRoadDotBudgets = (roads, ...rest) => {
    selected.push(...roads);
    return allocate(roads, ...rest);
  };
  const data = { roads: records() };
  const map = reuse ? new WeakMap() : undefined;
  const tile = parts.model.parseRoads(data, null, map);
  // The tile paint's preparation yields after its first station...
  const prep = prepareRoadSurfaces(tile, viewer, ground, undefined, {
    frameBudgetMs: 0,
  });
  // ...while the replacing snapshot is parsed.
  const final = parts.model.parseRoads(
    { roads: data.roads, replace: true },
    null,
    map,
  );
  const before = final[0].waypoints.map((p) => toLonLatH(p).height);
  await prep;
  const after = final[0].waypoints.map((p) => toLonLatH(p).height);
  // The surface is ready by the final paint: it measures at once.
  Object.assign(scene.globe, { tilesLoaded: true, getHeight: () => 750 });
  const orig = Cesium.SceneTransforms.worldToWindowCoordinates;
  Cesium.SceneTransforms.worldToWindowCoordinates = (s, pos) => {
    const h = Cesium.Cartographic.fromCartesian(pos).height;
    return h > 300 ? { x: 400, y: 300 } : { x: 400, y: 5000 };
  };
  try {
    const flow = createFlow(ctx);
    await flow.applyFlowThenRender(final, {}, 1, 1000, 'Loaded full');
  } finally {
    Cesium.SceneTransforms.worldToWindowCoordinates = orig;
  }
  return {
    before,
    after,
    reached: selected.includes(final[0]),
  };
}

for (const reuse of [false, true]) {
  test(`a failed tile measurement after the replacing parse keeps the reused road in the final selection (record reuse ${reuse ? 'on' : 'off, control'})`, async () => {
    const r = await run(reuse);
    assert.deepStrictEqual(
      r.after,
      r.before,
      'the tile measurement leaves the copy',
    );
    assert.ok(r.reached, 'the replacing road reaches budgeting');
  });
}
