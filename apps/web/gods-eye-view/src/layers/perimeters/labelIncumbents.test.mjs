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
import { ALLOCATION_ELASTIC } from '../../data/detectionPolicy.js';
import { LabelArbiter } from '../../data/labelArbiter.js';
import { buildFireLabel } from './cards.js';

// Fire labels as the overlay host hands them to the arbiter: priority = acres.
const cand = (key, priority, x, extra = {}) => ({
  key,
  layerId: 'fire-perimeter-labels',
  sourceId: key,
  priority,
  centerDistance: x,
  keyholeAlpha: 1,
  placements: [{ corner: 'N', rect: { x: x * 40, y: 0, w: 30, h: 12 } }],
  ...extra,
});

test('a new biggest fire gets a label once 64 smaller ones are shown', () => {
  const extra = {
    stateless: buildFireLabel(
      { id: 'x', acres: 1 },
      { gapPx: 0, range: [0, 1] },
    ).stateless,
  };
  const small = Array.from({ length: 64 }, (_, i) =>
    cand(`f${i}`, i + 1, i, extra),
  );
  const warm = new LabelArbiter();
  warm.solve(small, { capacity: 64, strategy: ALLOCATION_ELASTIC, now: 1000 });
  assert.equal(warm.selectedKeys.size, 64);
  const all = [...small, cand('big', 1000, 64, extra)];
  for (const now of [100000, 200000, 300000])
    warm.solve(all, { capacity: 64, strategy: ALLOCATION_ELASTIC, now });
  const fresh = new LabelArbiter();
  fresh.solve(all, { capacity: 64, strategy: ALLOCATION_ELASTIC, now: 1000 });
  assert.equal(
    fresh.selectedKeys.has('big'),
    true,
    'a fresh overlay labels the 1,000-acre fire',
  );
  assert.equal(
    warm.selectedKeys.has('big'),
    true,
    'a warm overlay labels it too',
  );
});
