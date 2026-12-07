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
import { createRecentImageryLayer } from './index.js';
import {
  BOX,
  candidate,
  fakeCatalog,
  fakeController,
  fakeRenderer,
  fakeThumbnails,
  manualTimers,
  settle,
} from './testDoubles.mjs';
import { bindFakeCesiumCamera } from '../../testSupport/fakeCameraPort.mjs';

const NOW = new Date('2026-09-21T15:00:00Z');

function fixture({ params, tenMetre } = {}) {
  const renderer = fakeRenderer();
  const thumbnails = fakeThumbnails();
  const catalog = fakeCatalog();
  const timers = manualTimers();
  const layer = createRecentImageryLayer({
    catalog,
    ...(tenMetre === undefined ? {} : { tenMetre }),
    renderer,
    thumbnails,
    host: () => ({ collection: {}, kind: 'globe' }),
    now: () => NOW,
    setTimeoutImpl: timers.setTimeoutImpl,
    clearTimeoutImpl: timers.clearTimeoutImpl,
  });
  if (params) layer.setParams(params);
  const viewer = { camera: {} };
  bindFakeCesiumCamera(viewer, {});
  layer.init(viewer, { panel: { invalidate() {} } });
  layer.attachMapStackController(fakeController());
  layer.attachDataManager({ adoptLayerParams: () => true });
  return {
    layer,
    thumbnails,
    catalog,
    timers,
    snap: () => layer.getSnapshot(),
  };
}

const hls = candidate('S30', '2026-09-18', 3);
const s2 = candidate('S2', '2026-09-19', 3);

test('after clicking the HLS preview, picking 10 m previews the S2 START HERE day', async () => {
  const f = fixture({ params: { detail: 'hls' } });
  f.layer.enable();
  f.layer.setBox(BOX);
  f.catalog.searches
    .at(-1)
    .resolve({ candidates: [hls], truncated: false, errors: [] });
  await settle();
  f.thumbnails.probe(hls.key, 'present');
  await settle();
  assert.equal(f.snap().shown.a, hls.key);
  f.layer.preview(hls.key);
  f.layer.setParams({ detail: '10m' });
  await settle();
  f.catalog.searches
    .at(-1)
    .resolve({ candidates: [s2], truncated: false, errors: [] });
  await settle();
  f.thumbnails.probe(s2.key, 'present');
  await settle();
  const s = f.snap();
  assert.equal(s.recommended?.key, s2.key);
  assert.equal(
    s.shown.a,
    s2.key,
    'map stays blank: the stale click hold blocks the S2 preview',
  );
});
