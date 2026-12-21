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
import { createFloorPins } from './floorPins.js';
import { settleFloors } from '../testSupport/fakeGroundFloor.mjs';

test('a request for a floorless place made while another read runs is kept', async () => {
  const cache = new Map();
  const resolves = [];
  let release = () => {};
  const floor = {
    cachedGroundFloor: (lat, lon) => cache.get(`${lat},${lon}`) ?? null,
    resolveGroundFloorCells: (points) => {
      resolves.push(points.map(({ lat, lon }) => `${lat},${lon}`));
      return new Promise((r) => {
        release = (fill) => {
          release = () => {};
          for (const [k, v] of fill) cache.set(k, v);
          r();
        };
      });
    },
  };
  let shown = [];
  const render = () => {
    pins.begin();
    const p = shown.map(([a, b]) => pins.place(a, b));
    pins.warm();
    return p;
  };
  const pins = createFloorPins({
    groundFloor: floor,
    redraw: () => render(),
    live: () => true,
  });
  // A fails: the clamped redraw asks once more, and that read fails too.
  shown = [[12, 30]];
  render();
  await settleFloors();
  release([]);
  await settleFloors();
  release([]);
  await settleFloors();
  assert.deepEqual(pins.peek(12, 30), { height: 0, clamp: 'clampGround' });
  // B is shown next to the clamped A, and its read runs.
  shown = [
    [12, 30],
    [13, 31],
  ];
  render();
  await settleFloors();
  // A render made while that read runs asks for A again.
  render();
  // B lands (the service is back): its redraw must not drop A's request.
  release([['13,31', 200]]);
  await settleFloors();
  release([['12,30', 120]]);
  await settleFloors();
  assert.deepEqual(resolves, [
    ['12,30'],
    ['12,30'],
    ['12,30', '13,31'],
    ['12,30'],
  ]);
  assert.equal(pins.peek(12, 30).floor, 120, 'A asked again and on its floor');
});
