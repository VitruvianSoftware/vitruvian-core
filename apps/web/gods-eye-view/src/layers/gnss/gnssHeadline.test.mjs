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

function layerWith(getSnapshot, now) {
  const viewer = { scene: { globe: { show: true } } };
  bindFakeDraw(viewer, { camera: fakeCameraPort().port });
  const layer = createGnssIntegrityLayer({
    source: { getSnapshot },
    viewAnchor: () => ({ latitude: 50, longitude: 30 }),
    now,
    monotonicNow: () => 10_000,
  });
  layer.init(viewer);
  return layer;
}

test('no numeric headline while the first sample is pending or failed', async (t) => {
  let now = 10_000;
  let fail = true;
  const layer = layerWith(
    async () => {
      if (fail) throw new Error('network down');
      return { ageMs: 500, rows: [] };
    },
    () => now,
  );
  t.after(() => layer.destroy());
  layer.enable();
  // Pending: nothing sampled yet.
  assert.equal(
    layer.getContextSummary({ population: layer.getContextPopulation() })
      ?.headline,
    undefined,
    'pending: no "0 areas"',
  );
  await layer.update();
  assert.equal(
    layer.getStats().lastUpdate ?? null,
    null,
    'no successful sample yet',
  );
  assert.equal(
    layer.getContextSummary({ population: layer.getContextPopulation() })
      ?.headline,
    undefined,
    'failed: no "0 areas"',
  );
  // A successful empty sample may say "0 areas".
  now += 30_000; // The failed read starts a retry cooldown.
  fail = false;
  assert.equal(await layer.update(), true);
  assert.equal(
    layer.getContextSummary({ population: layer.getContextPopulation() })
      .headline,
    '0 areas',
  );
});
