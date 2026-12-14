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

// Auto detail: Sentinel-2 at 10 m and Landsat at 30 m. Sentinel-2's 30 m
// copy (HLS S30) of a date the 10 m search listed stays out; a chosen
// Detail, a failed 10 m search, a date it did not list, or a pin keeps it.
import test from 'node:test';
import assert from 'node:assert/strict';
const { createRecentImageryLayer } = await import('./index.js');
const {
  candidate,
  fakeCatalog,
  fakeController,
  fakeRenderer,
  fakeThumbnails,
  manualTimers,
  settle,
} = await import('./testDoubles.mjs');
const { bindFakeCesiumCamera } =
  await import('../../testSupport/fakeCameraPort.mjs');

const QBOX = { west: -9780000, south: 3020000, east: -9770000, north: 3030000 };
const s2 = candidate('S2', '2026-09-19', 3);
// The same pass at 30 m, a pass Earth Search did not list, and Landsat.
const s30 = candidate('S30', '2026-09-19', 3);
const s30only = candidate('S30', '2026-09-18', 3);
const l30 = candidate('L30', '2026-09-17', 3);

async function fixture({ params = {}, errors = [] } = {}) {
  const catalog = fakeCatalog();
  const timers = manualTimers();
  const layer = createRecentImageryLayer({
    catalog,
    renderer: fakeRenderer(),
    thumbnails: fakeThumbnails(),
    host: () => ({ collection: {}, kind: 'globe' }),
    now: () => new Date('2026-09-21T15:00:00Z'),
    setTimeoutImpl: timers.setTimeoutImpl,
    clearTimeoutImpl: timers.clearTimeoutImpl,
  });
  const viewer = { camera: {} };
  bindFakeCesiumCamera(viewer, {});
  layer.init(viewer, { panel: { invalidate() {} } });
  layer.attachMapStackController(fakeController());
  layer.attachDataManager({ adoptLayerParams: () => true });
  layer.enable();
  layer.setParams({ ...QBOX, ...params });
  for (const search of catalog.searches)
    search.resolve({
      candidates: errors.length ? [s30, s30only, l30] : [s2, s30, s30only, l30],
      errors,
      s2Cutoff: null,
    });
  await settle();
  return {
    layer,
    keys: () => layer.getSnapshot().candidates.map((c) => c.key),
  };
}

test('Auto lists Sentinel-2 at 10 m and Landsat at 30 m, not Sentinel-2’s 30 m copy of the same pass', async () => {
  const { keys } = await fixture();
  assert.deepEqual(keys(), [s2.key, s30only.key, l30.key]);
});

test('a chosen 30 m Detail lists Sentinel-2’s 30 m days', async () => {
  const { keys } = await fixture({ params: { detail: '30m' } });
  assert.ok(keys().includes(s30.key));
});

test('when the 10 m search fails, Auto lists the 30 m Sentinel-2 days instead', async () => {
  const { keys } = await fixture({
    errors: [{ product: 'S2', message: 'HTTP 503' }],
  });
  assert.deepEqual(keys(), [s30.key, s30only.key, l30.key]);
});

test('a pinned 30 m Sentinel-2 day stays listed in Auto', async () => {
  const { keys } = await fixture({ params: { a: s30.key } });
  assert.ok(keys().includes(s30.key));
});
