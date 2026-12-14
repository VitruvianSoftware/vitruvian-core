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
import { createLocalGeoJsonLayer as createLayer } from './localGeojsonCore.js';
import { localGeoJsonServices } from '../app/localGeojsonServices.js';
import { bindFakeGroundRenderer } from '../testSupport/fakeGroundRenderer.mjs';

// A pan below the gate over 144 halls, 16 ms frames. Every plan changes the
// fill set here (the camera moves ~75 m a frame), so the gaps between fill
// set changes are the gaps between plans. Without surface sampling they are
// 464 ms; with sampling the last continuation walk of a run moves
// _lastVisibilityUpdate and the preRender early return skips the footprint
// deadline until the next visibility walk.
async function panGaps(t, sampleHeight) {
  let nowMs = 1_000_000;
  const original = performance.now;
  performance.now = () => nowMs;
  t.after(() => {
    performance.now = original;
  });
  const lon0 = -77.5,
    lat0 = 39.0,
    N = 12,
    step = 0.02;
  const lines = [];
  for (let i = 0; i < N * N; i++) {
    const lon = lon0 + (i % N) * step,
      lat = lat0 + Math.floor(i / N) * step;
    lines.push(
      JSON.stringify({
        type: 'Feature',
        id: `dc-${i}`,
        properties: { tags: {} },
        geometry: {
          type: 'Polygon',
          coordinates: [
            [
              [lon, lat],
              [lon + 0.001, lat],
              [lon + 0.001, lat + 0.001],
              [lon, lat],
            ],
          ],
        },
      }),
    );
  }
  const originalFetch = globalThis.fetch;
  const originalWindow = globalThis.window;
  globalThis.fetch = async () => ({
    ok: true,
    status: 200,
    text: async () => lines.join('\n'),
  });
  globalThis.window = { dispatchEvent() {} };
  const viewer = {};
  const fake = bindFakeGroundRenderer(viewer, {
    sampleHeight,
    surface: () => 100,
    eye: { lon: lon0, lat: lat0, height: 5_000_000 },
    canvas: { width: 1440, height: 900 },
  });
  const host = { setVisible() {}, setEntries() {}, clearSource() {} };
  const layer = createLayer(
    {
      id: 'local-datacenters',
      url: '/x.geojsonl',
      name: 'DC',
      color: '#0ff',
      footprintMinPx: 6,
      overlayHost: host,
      projectToWindow: () => ({ x: 700, y: 450 }),
      inputFor: () => ({
        onClick: () => () => {},
        suspendCamera: () => () => {},
      }),
    },
    { ...localGeoJsonServices, overlayHost: host },
  );
  try {
    await layer.enable(viewer);
  } finally {
    globalThis.fetch = originalFetch;
  }
  t.after(() => {
    layer.destroy(viewer);
    fake.unbind();
    if (originalWindow === undefined) delete globalThis.window;
    else globalThis.window = originalWindow;
  });
  fake.preRender.raise();
  let lon = lon0 + 0.03,
    lat = lat0 + 0.03;
  fake.setEye(lon, lat, 8_000);
  fake.moveEnd.raise();
  nowMs += 500;
  const keys = () => [...fake.set('fills').items.keys()].sort().join(',');
  let last = keys();
  const changes = [];
  for (let f = 0; f < 200; f++) {
    fake.preRender.raise();
    const k = keys();
    if (k !== last) changes.push(f * 16);
    last = k;
    lon += 0.0006;
    lat += 0.0006;
    fake.setEye(lon, lat, 8_000);
    nowMs += 16;
  }
  return changes.slice(1).map((ms, i) => ms - changes[i]);
}

test('control: without surface sampling the fill set is replanned every 464 ms', async (t) => {
  const gaps = await panGaps(t, false);
  assert.ok(gaps.length >= 4);
  assert.ok(
    gaps.every((g) => g <= 480),
    `gaps ${gaps}`,
  );
});

test('surface sampling does not postpone the 450 ms footprint plan', async (t) => {
  const gaps = await panGaps(t, true);
  assert.ok(gaps.length >= 4);
  assert.ok(
    gaps.every((g) => g <= 480),
    `gaps ${gaps}`,
  );
});
