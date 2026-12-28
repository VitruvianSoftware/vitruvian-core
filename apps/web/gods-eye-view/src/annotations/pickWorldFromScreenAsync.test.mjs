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
import { bindRenderer } from '../render/rendererOf.js';
import { fromDegreesInto } from '../geo/ellipsoid.js';
import { applicationServices } from '../services/application.js';
import { createAnnotationResolver } from './resolver.js';

const { pickWorldFromScreen, pickWorldFromScreenAsync } =
  createAnnotationResolver({ featureSource: applicationServices.features });

const at = (lon, lat, height = 0) => {
  const out = { x: 0, y: 0, z: 0 };
  fromDegreesInto(lon, lat, height, out);
  return out;
};

// Per canvas pixel: what each stage of the cascade answers there.
const STAGES = new Map([
  // A depth hit.
  ['0,0', { position: at(1, 2, 30), ellipsoid: at(1, 2), globe: null }],
  // A degenerate depth pick falls to the ellipsoid.
  [
    '200,0',
    { position: { x: NaN, y: 0, z: 0 }, ellipsoid: at(3, 4), globe: null },
  ],
  // Sky: no depth, no ellipsoid, the globe along the ray.
  ['200,100', { position: null, ellipsoid: null, globe: at(5, 6, 900) }],
  // Nothing at all.
  ['100,50', { position: null, ellipsoid: null, globe: null }],
  // A centre-of-the-earth depth pick and no ellipsoid: the globe.
  [
    '0,100',
    { position: { x: 1, y: 1, z: 1 }, ellipsoid: null, globe: at(7, 8) },
  ],
]);
const POINTS = [
  [0, 0],
  [1, 0],
  [1, 1],
  [0.5, 0.5],
  [0, 1],
];

function bindFakeQuery(t, { pickPositionsAsync } = {}) {
  const viewer = {};
  const asked = [];
  const stage = (x, y) => STAGES.get(`${x},${y}`);
  const query = {
    pickPosition: (x, y) => stage(x, y).position,
    pickEllipsoid: (x, y) => stage(x, y).ellipsoid,
    pickRay: (x, y) => ({ x, y }),
    pickGlobe: (ray) => stage(ray.x, ray.y).globe,
    pickPositionsAsync:
      pickPositionsAsync ??
      ((points) => {
        asked.push(points);
        return Promise.resolve(points.map(({ x, y }) => ({ ...stage(x, y) })));
      }),
  };
  const unbind = bindRenderer(viewer, {
    query,
    canvas: { clientWidth: 200, clientHeight: 100 },
  });
  t.after(unbind);
  return { viewer, asked };
}

test('the asynchronous pick answers each point as the synchronous cascade does', async (t) => {
  const { viewer, asked } = bindFakeQuery(t);
  const hits = await pickWorldFromScreenAsync(viewer, POINTS);
  assert.deepEqual(asked, [
    [
      { x: 0, y: 0 },
      { x: 200, y: 0 },
      { x: 200, y: 100 },
      { x: 100, y: 50 },
      { x: 0, y: 100 },
    ],
  ]);
  assert.deepEqual(
    hits,
    POINTS.map(([x, y]) => pickWorldFromScreen(viewer, x, y)),
  );
  assert.equal(hits[3], null);
  assert.ok(Math.abs(hits[0].height - 30) < 1e-6);
});

test('without asynchronous picks the caller picks synchronously; a failed read rejects and a disposed renderer answers null', async (t) => {
  const none = bindFakeQuery(t, { pickPositionsAsync: () => null });
  assert.equal(pickWorldFromScreenAsync(none.viewer, POINTS), null);
  assert.equal(pickWorldFromScreenAsync({}, POINTS), null);
  const lost = new Error('lost');
  const failing = bindFakeQuery(t, {
    pickPositionsAsync: () => Promise.reject(lost),
  });
  await assert.rejects(pickWorldFromScreenAsync(failing.viewer, POINTS), lost);
  const disposed = bindFakeQuery(t, {
    pickPositionsAsync: () => Promise.resolve(null),
  });
  assert.equal(await pickWorldFromScreenAsync(disposed.viewer, POINTS), null);
});
