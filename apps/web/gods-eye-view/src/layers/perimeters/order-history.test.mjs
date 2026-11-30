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
import {
  AT,
  HOUR,
  fireAt,
  piece,
  snapshot,
  harness,
} from '../../testSupport/perimeterLayerHarness.mjs';

/** The pieces in fill draw order across the layer's fill sets, oldest set first. */
const fillOrder = (h) => {
  const out = [];
  for (const id of h.renderer.testing.sets()) {
    if (!id.startsWith('fire-perimeters:') || !id.endsWith(':fills')) continue;
    for (const itemId of h.renderer.testing.setRecord(id).items.keys())
      out.push(itemId.split(':').slice(1, 3).join(':'));
  }
  return out;
};

test('an older piece that arrives late is drawn under the newer one, as a fresh draw does', async () => {
  const fires = [fireAt('a', -120, 38)];
  const A = piece('a', 'A', AT - 40 * HOUR);
  const B = piece('a', 'B', AT - HOUR);
  let pieces = [B];
  const h = harness(() => snapshot(fires, pieces));
  await h.layer.update();
  pieces = [A, B];
  await h.layer.update();
  const fresh = harness(() => snapshot(fires, pieces));
  await fresh.layer.update();
  assert.deepEqual(fresh.items('fills').size, 2);
  assert.deepEqual(fillOrder(h), fillOrder(fresh));
  h.layer.destroy();
  fresh.layer.destroy();
});

test('a replaced older piece keeps its place under the newer one', async () => {
  const fires = [fireAt('a', -120, 38)];
  const B = piece('a', 'B', AT - HOUR);
  let pieces = [piece('a', 'A1', AT - 40 * HOUR), B];
  const h = harness(() => snapshot(fires, pieces));
  await h.layer.update();
  pieces = [piece('a', 'A2', AT - 40 * HOUR), B];
  await h.layer.update();
  const fresh = harness(() => snapshot(fires, pieces));
  await fresh.layer.update();
  assert.deepEqual(fillOrder(h), fillOrder(fresh));
  h.layer.destroy();
  fresh.layer.destroy();
});
