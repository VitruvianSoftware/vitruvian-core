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

// When many pieces leave a fill set together, one write releases them.
import assert from 'node:assert/strict';
import * as Cesium from 'cesium';
import test from 'node:test';
import {
  fakeScene,
  all,
  circle,
} from '../../testSupport/perimeterCesiumScene.mjs';
import './draw.js';

test('a fire of many pieces merged: one release rebuilds the source once', async () => {
  const { createFirePerimetersLayer } =
    await import('../../layers/perimeters/index.js');
  const scene = fakeScene();
  const viewer = { scene };
  const pieceCount = 100;
  const fires = [
    { id: 'A', containedPct: 0, anchor: { lon: -120, lat: 38 } },
    { id: 'B', containedPct: 0, anchor: { lon: -110, lat: 38 } },
  ];
  const P = (fireId, id, ring) => ({
    id,
    fireId,
    born: null,
    polygons: [[ring]],
    outline: [ring],
  });
  const big = circle(-120, 38, 0.05, 6499);
  let pieces = [P('A', 'v1/0', big)];
  for (let i = 1; i <= pieceCount; i++)
    pieces.push(P('A', `v1/${i}`, circle(-119.5 + i * 0.001, 38.2, 0.0005, 4)));
  pieces.push(P('B', 'v1', circle(-110, 38, 0.05, 4999)));
  const { findDraw } = await import('../rendererOf.js');
  const draw = findDraw(viewer);
  const removes = [];
  const shapes = draw.shapes.bind(draw);
  draw.shapes = (spec) => {
    const set = shapes(spec);
    const remove = set.remove.bind(set);
    set.remove = (ids) => (removes.push(ids.length), remove(ids));
    return set;
  };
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
  const mk = (g) => {
    if (!g.ready) Object.defineProperty(g, 'ready', { value: true });
  };
  assert.equal(await layer.update(viewer), true);
  grounds().forEach(mk);
  frame();
  frame();
  pieces = [P('A', 'v2/0', circle(-120, 38, 0.06, 6499)), pieces.at(-1)];
  assert.equal(await layer.update(viewer), true);
  frame();
  grounds().forEach(mk);
  removes.length = 0;
  const t0 = performance.now();
  frame();
  const ms = performance.now() - t0;
  layer.destroy();
  assert.deepEqual(
    removes,
    [pieceCount],
    `one source write for the release (${removes.length} remove calls, ${ms.toFixed(0)} ms)`,
  );
});
