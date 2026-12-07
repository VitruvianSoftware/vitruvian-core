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

function fixture({
  detail,
  now = new Date('2026-09-21T15:00:00Z'),
  tenMetre,
} = {}) {
  const renderer = fakeRenderer();
  const thumbnails = fakeThumbnails();
  const catalog = fakeCatalog();
  const timers = manualTimers();
  const controller = fakeController();
  const opts = {
    catalog,
    renderer,
    thumbnails,
    host: () => ({ collection: {}, kind: 'globe' }),
    now: () => now,
    setTimeoutImpl: timers.setTimeoutImpl,
    clearTimeoutImpl: timers.clearTimeoutImpl,
  };
  if (tenMetre !== undefined) opts.tenMetre = tenMetre;
  const layer = createRecentImageryLayer(opts);
  if (detail) layer.setParams({ detail });
  const viewer = { camera: {} };
  bindFakeCesiumCamera(viewer, {});
  layer.init(viewer, { panel: { invalidate() {} } });
  layer.attachMapStackController(controller);
  layer.attachDataManager({ adoptLayerParams: () => true });
  return {
    layer,
    renderer,
    thumbnails,
    catalog,
    controller,
    timers,
    snap: () => layer.getSnapshot(),
  };
}
const QBOX = { west: -9780000, south: 3020000, east: -9770000, north: 3030000 };
const keys = (s) => s.candidates.map((c) => c.key);

const hlsDay = candidate('S30', '2026-09-18', 3);
const s2Day = candidate('S2', '2026-09-19', 3);

test('A s2 return: 10m -> HLS only -> 10m (settled and unsettled)', async () => {
  for (const order of ['settled', 'early-switch']) {
    const f = fixture({ detail: '10m' });
    f.layer.enable();
    f.layer.setParams(QBOX);
    const s1 = f.catalog.searches.at(-1);
    assert.equal(s1.request.s2, true);
    assert.equal(s1.request.nasa, false);
    s1.resolve({ candidates: [s2Day], errors: [], s2Cutoff: null });
    await settle();
    f.thumbnails.probe(s2Day.key, 'present');
    assert.deepEqual(keys(f.snap()), [s2Day.key]);
    f.layer.setSources({ s2: false, hls: true, viirs: false });
    const s2 = f.catalog.searches.at(-1);
    assert.equal(s2.request.s2, false);
    assert.equal(s2.request.nasa, true);
    if (order === 'early-switch') f.layer.setParams({ detail: '10m' });
    s2.resolve({ candidates: [hlsDay], errors: [] });
    await settle();
    if (order === 'settled') {
      assert.deepEqual(keys(f.snap()), [hlsDay.key]);
      f.layer.setParams({ detail: '10m' });
    }
    await settle();
    const s = f.snap();
    assert.deepEqual(keys(s), [s2Day.key], 'S2 day should be back at 10m');
  }
});
