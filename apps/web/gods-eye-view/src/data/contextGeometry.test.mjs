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
import {
  contextLine,
  linePointWithinRadius,
  linePointInRect,
} from './contextGeometry.js';

test('out-of-range vertices are excluded from rectangle and radius queries', () => {
  const path = contextLine([
    { lat: 0, lon: 181 },
    { lat: 91, lon: 0 },
  ]);
  assert.deepEqual(path.points(), []);
  const start = performance.now();
  const center = { lat: 0, lon: 0 };
  assert.equal(
    linePointInRect([path], { west: -1, east: 1, south: -1, north: 1 }, center),
    null,
  );
  assert.equal(linePointWithinRadius([path], center, 100), null);
  assert.ok(performance.now() - start < 250);
});

test('spherical clipping uses the valid segment of a path with an out-of-range longitude', () => {
  const from = { lat: 0, lon: -2 };
  const to = { lat: 0, lon: 2 };
  const path = contextLine([from, { lat: 0, lon: 1e10 }, to]);
  assert.deepEqual(path.points(), [from, to]);

  const center = { lat: 0, lon: 0 };
  const start = performance.now();
  const point = linePointInRect(
    [path],
    { west: -1, east: 1, south: -1, north: 1 },
    center,
    true,
  );
  assert.ok(performance.now() - start < 250);
  assert.equal(point.lat, 0);
  assert.ok(Math.abs(point.lon) < 0.001);
});
