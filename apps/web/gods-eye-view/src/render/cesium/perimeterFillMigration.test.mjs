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

// A revised fire whose old fill set empties keeps a ready, shown fill while
// its replacement builds in another set.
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

test('a revised fire keeps a ready fill while its new fill set builds', async () => {
  const { createFirePerimetersLayer } =
    await import('../../layers/perimeters/index.js');
  const scene = fakeScene();
  const viewer = { scene };
  const fires = [
    { id: 'A', containedPct: 0, anchor: { lon: -120, lat: 38 } },
    { id: 'B', containedPct: 0, anchor: { lon: -118, lat: 38 } },
  ];
  const a1 = circle(-120, 38, 0.05, 6499);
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
  const grounds = () =>
    scene.added
      .flatMap((h) => all(h))
      .filter((p) => p instanceof Cesium.GroundPrimitive);
  const readyAll = () => {
    for (const g of grounds())
      if (!g.ready) Object.defineProperty(g, 'ready', { value: true });
  };
  const visibleFires = () => {
    const out = new Set();
    for (const g of grounds())
      if (g.ready && g.show)
        for (const inst of g.geometryInstances ?? [])
          out.add(inst.id.meta?.fireId ?? String(inst.id.id).split(':')[1]);
    return [...out].sort();
  };
  assert.equal(await layer.update(viewer), true);
  readyAll();
  frame();
  frame();
  assert.deepEqual(visibleFires(), ['A', 'B'], 'both filled at first');
  // WFIGS edits A: a new version, a new piece id; B unchanged.
  pieces = [
    { id: 'v2/0', fireId: 'A', born: null, polygons: [[a2]], outline: [a2] },
    pieces[1],
  ];
  assert.equal(await layer.update(viewer), true);
  frame();
  const during = visibleFires();
  frame();
  readyAll();
  frame();
  frame();
  const after = visibleFires();
  assert.deepEqual(after, ['A', 'B'], 'both filled once ready');
  assert.deepEqual(
    during,
    ['A', 'B'],
    'A keeps a ready fill while the new one builds',
  );
  layer.destroy();
});
