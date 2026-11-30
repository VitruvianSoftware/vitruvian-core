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
import { createGnssIntegrityLayer } from './index.js';
import { fakeCameraPort } from '../../testSupport/fakeCameraPort.mjs';
import { bindFakeDraw } from '../../testSupport/fakeDrawPort.mjs';

const row = (hex, lat, lon, degraded) => ({
  hex,
  lat,
  lon,
  nic: degraded ? 0 : 8,
  nacp: degraded ? 0 : 10,
  gpsLost: false,
  degraded,
});

function layerWith(rows, options = {}) {
  const viewer = { scene: { globe: { show: true } } };
  bindFakeDraw(viewer, { camera: fakeCameraPort().port });
  const layer = createGnssIntegrityLayer({
    source: { getSnapshot: async () => ({ ageMs: 500, rows }) },
    viewAnchor: () => ({ latitude: 50, longitude: 30 }),
    now: () => 10_000,
    monotonicNow: () => 10_000,
    ...options,
  });
  layer.init(viewer);
  return layer;
}

test('getValueAt reads the binned cell under a point', async () => {
  const layer = layerWith([
    row('a1', 50.0, 30.0, false),
    row('a2', 50.001, 30.001, false),
    row('a3', 50.002, 30.002, true),
    // A second cell far away where every aircraft reports low accuracy.
    row('b1', 10.0, 10.0, true),
    row('b2', 10.001, 10.001, true),
    row('b3', 10.002, 10.002, true),
  ]);
  assert.equal(layer.getValueAt(50, 30), null, 'off');
  layer.enable();
  assert.equal(await layer.update(), true);
  const ok = layer.getValueAt(50.0005, 30.0005);
  assert.equal(ok.value, 'Low-accuracy score < 2%');
  assert.equal(ok.detail, '1 of 3 aircraft reported low accuracy');
  assert.equal(ok.at, 9_500);
  const bad = layer.getValueAt(10.0005, 10.0005);
  assert.equal(bad.value, 'Low-accuracy score > 10%');
  assert.equal(bad.detail, '3 of 3 aircraft reported low accuracy');
  assert.equal(layer.getValueAt(-40, 100), null, 'no aircraft there');
  assert.equal(layer.getValueAt(Number.NaN, 30), null);
  assert.equal(layer.getValueAt(95, 30), null);
  layer.disable();
  assert.equal(layer.getValueAt(50, 30), null);
  layer.destroy();
});

test('getValueAt reads the same populated cell on either side of the dateline', async (t) => {
  const layer = layerWith([
    row('a1', 0, 179.999, false),
    row('a2', 0, -179.999, true),
  ]);
  t.after(() => layer.destroy());
  layer.enable();
  assert.equal(await layer.update(), true);
  assert.equal(layer.getStats().count, 1);
  const east = layer.getValueAt(0, 179.999);
  assert.equal(east?.at, 9_500);
  assert.deepEqual(layer.getValueAt(0, -179.999), east);
});

test('a point keeps the newest observation time in its own GNSS cell', async (t) => {
  let now = 10_000;
  let rows = [row('a1', 50, 30, false)];
  const layer = layerWith([], {
    now: () => now,
    windowMs: 5_000,
    source: { getSnapshot: async () => ({ ageMs: 500, rows }) },
  });
  t.after(() => layer.destroy());
  layer.enable();
  await layer.update();
  now += 2_000;
  rows = [row('a2', 50, 30, true)];
  await layer.update();
  now += 2_000;
  rows = [row('b1', 10, 10, false)];
  await layer.update();
  assert.equal(layer.getStats().lastUpdate, 13_500);
  assert.equal(layer.getValueAt(10, 10).at, 13_500);
  assert.equal(layer.getValueAt(50, 30).at, 11_500);
  now = 17_000;
  rows = [];
  await layer.update();
  assert.equal(layer.getValueAt(50, 30), null);
  assert.equal(layer.getValueAt(10, 10).at, 13_500);
});
