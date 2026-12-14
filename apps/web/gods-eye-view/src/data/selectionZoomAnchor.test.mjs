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
import { claimSelection, releaseSelection } from './clickSelect.js';
import { selectionZoomAnchor } from './selectionZoomAnchor.js';

test('nothing selected, or a selection its layer gives no anchor: none', () => {
  releaseSelection('flights');
  assert.equal(selectionZoomAnchor(), null);
  claimSelection('places', 'x');
  assert.equal(selectionZoomAnchor(), null);
  releaseSelection('places');
});

test('the layer’s anchor: its drawn position, follow minimum and speed', () => {
  claimSelection('flights', 'abc123', {
    zoomAnchor: () => ({
      position: { x: 6_390_000, y: 1, z: 2 },
      minRangeM: 150,
      speedMps: 230,
    }),
  });
  assert.deepEqual(selectionZoomAnchor(), {
    position: { x: 6_390_000, y: 1, z: 2 },
    key: 'flights:abc123',
    minRangeM: 150,
    speedMps: 230,
  });
  releaseSelection('flights');
});

test('each selection has its own key', () => {
  const zoomAnchor = () => ({ position: { x: 1, y: 2, z: 3 } });
  claimSelection('flights', 'a', { zoomAnchor });
  const a = selectionZoomAnchor().key;
  claimSelection('flights', 'b', { zoomAnchor });
  const b = selectionZoomAnchor().key;
  claimSelection('vessels', 'a', { zoomAnchor });
  const c = selectionZoomAnchor().key;
  assert.equal(new Set([a, b, c]).size, 3);
  releaseSelection('vessels');
});

test('the speed is as fast as the thing moves on screen: at its clock\'s rate', () => {
  const zoomAnchor = () => ({
    position: { x: 1, y: 2, z: 3 },
    speedMps: 200,
    clockId: 'flights',
  });
  claimSelection('flights', 'a', { zoomAnchor });
  const clock = (state) => ({ getState: () => state });
  const playing = { live: false, following: ['flights'], playing: true };
  assert.equal(selectionZoomAnchor(clock({ live: true })).speedMps, 200);
  assert.equal(selectionZoomAnchor(clock({ ...playing, rate: 16 })).speedMps, 3200);
  assert.equal(
    selectionZoomAnchor(clock({ ...playing, playing: false, rate: 16 })).speedMps,
    0,
    'paused',
  );
  assert.equal(
    selectionZoomAnchor(clock({ ...playing, following: [], rate: 16 })).speedMps,
    200,
    'a layer not on the world clock',
  );
  releaseSelection('flights');
});

test('no position yet, a throwing layer, or a nonsense speed', () => {
  claimSelection('flights', 'a', { zoomAnchor: () => ({ position: null }) });
  assert.equal(selectionZoomAnchor(), null);
  claimSelection('flights', 'b', {
    zoomAnchor: () => {
      throw new Error('gone');
    },
  });
  assert.equal(selectionZoomAnchor(), null);
  claimSelection('flights', 'c', {
    zoomAnchor: () => ({ position: { x: 1, y: 2, z: 3 }, speedMps: -5 }),
  });
  assert.equal(selectionZoomAnchor().speedMps, undefined);
  claimSelection('flights', 'd', {
    zoomAnchor: () => ({ position: { x: 1, y: 2, z: 3 }, speedMps: 9e9 }),
  });
  assert.equal(selectionZoomAnchor().speedMps, 12_000);
  releaseSelection('flights');
});
