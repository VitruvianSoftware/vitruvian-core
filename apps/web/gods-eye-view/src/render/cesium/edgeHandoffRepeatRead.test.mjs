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

// Reading the same snapshot again while a fire changes edge groups keeps
// its old edge and halo until the new group is drawn.
import assert from 'node:assert/strict';
import * as Cesium from 'cesium';
import test from 'node:test';
import {
  fakeScene,
  all,
  circle,
  square,
} from '../../testSupport/perimeterCesiumScene.mjs';
import './draw.js';

test('a repeated read keeps the departing fire’s edge and halo', async () => {
  const { createFirePerimetersLayer } =
    await import('../../layers/perimeters/index.js');
  const scene = fakeScene();
  const viewer = { scene };
  const fires = [
    { id: 'A', containedPct: 0, anchor: { lon: -120, lat: 38 } },
    { id: 'B', containedPct: 0, anchor: { lon: -118, lat: 38 } },
  ];
  const a1 = square(-120, 38);
  const a2 = circle(-120, 38, 0.06, 6499);
  const b = square(-118, 38);
  let pieces = [
    { id: 'v1/0', fireId: 'A', born: null, polygons: [[a1]], outline: [a1] },
    { id: 'v1/0', fireId: 'B', born: null, polygons: [[b]], outline: [b] },
  ];
  const layer = createFirePerimetersLayer({
    source: {
      getSnapshot: async () => ({ at: null, revision: null, fires, pieces }),
    },
  });
  layer.init(viewer);
  layer.enable(viewer);
  const frame = () => {
    scene.preRender.raiseEvent();
    scene.postRender.raiseEvent();
  };
  const lines = () =>
    scene.added
      .flatMap((h) => all(h))
      .filter((p) => p instanceof Cesium.GroundPolylinePrimitive);
  const firesOf = (g) =>
    new Set(
      (g.geometryInstances ?? []).map(
        (inst) => inst.id.meta?.fireId ?? String(inst.id.id).split(':')[1],
      ),
    );
  const makeReady = (g) => {
    if (!g.ready) Object.defineProperty(g, 'ready', { value: true });
  };
  const edgesOf = (fire) =>
    lines().filter((g) => g.ready && g.show && firesOf(g).has(fire)).length;
  assert.equal(await layer.update(viewer), true);
  lines().forEach(makeReady);
  frame();
  frame();
  assert.equal(edgesOf('A'), 2, 'A has an edge and a halo at first');
  // A grows past its group's room and moves to a group of its own.
  pieces = [
    { id: 'v2/0', fireId: 'A', born: null, polygons: [[a2]], outline: [a2] },
    pieces[1],
  ];
  assert.equal(await layer.update(viewer), true);
  frame();
  // The same snapshot read again before A's new group is ready.
  assert.equal(await layer.update(viewer), true);
  frame();
  const pending = lines().filter((g) => !g.ready);
  // Let other groups finish before A's new group.
  for (const g of pending) if (!firesOf(g).has('A')) makeReady(g);
  frame();
  frame();
  const during = edgesOf('A');
  lines().forEach(makeReady);
  frame();
  frame();
  // Once A's new group is drawn, the group it left is written without it:
  // that rebuild is made ready too.
  lines().forEach(makeReady);
  frame();
  frame();
  const after = edgesOf('A');
  assert.equal(after, 2, 'A has an edge and a halo once ready');
  assert.equal(
    during,
    2,
    'A keeps a ready edge and halo while its new group builds',
  );
  layer.destroy();
});
