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
import { floorNearEye } from './recordPolicy.js';

test('a floor is near the eye within 150 km of the camera, its height counted', () => {
  // Right under a camera 2 km up.
  assert.equal(floorNearEye(39, -77, 2, 39, -77), true);
  // 100 km along the ground from a low camera.
  assert.equal(floorNearEye(39, -77, 2, 39.9, -77), true);
  // 200 km along the ground.
  assert.equal(floorNearEye(39, -77, 2, 40.8, -77), false);
  // Right under a camera 200 km up.
  assert.equal(floorNearEye(39, -77, 200, 39, -77), false);
  // Right under a whole-globe view.
  assert.equal(floorNearEye(39, -77, 23_000, 39, -77), false);
  // No camera.
  assert.equal(floorNearEye(null, null, 0, 39, -77), false);
  // An unknown height counts as on the ground.
  assert.equal(floorNearEye(39, -77, Number.NaN, 39, -77), true);
  // Another radius.
  assert.equal(floorNearEye(39, -77, 2, 39.1, -77, 25), true);
  assert.equal(floorNearEye(39, -77, 30, 39, -77, 25), false);
});
