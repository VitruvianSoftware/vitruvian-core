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
import { test } from 'node:test';
import {
  BUFFER_LIMITS,
  bufferProblem,
  bufferStart,
  bufferStops,
  bufferable,
} from './bufferRules.js';

const DEF = { buffers: true };

test('an area, a line and a point take a buffer; the view and an item do not', () => {
  assert.equal(bufferable(DEF, { kind: 'aoi', geometry: 'polygon' }), 'polygon');
  assert.equal(bufferable(DEF, { kind: 'aoi', geometry: 'line' }), 'line');
  assert.equal(bufferable(DEF, { kind: 'aoi', geometry: 'point' }), 'point');
  assert.equal(bufferable(DEF, { kind: 'scene' }), null);
  assert.equal(bufferable({ buffers: false }, { kind: 'aoi', geometry: 'point' }), null);
});

test('a point, like a line, only grows', () => {
  assert.deepEqual(BUFFER_LIMITS.point, [0, 50]);
  assert.equal(bufferProblem(2, 'point'), null);
  assert.match(bufferProblem(-1, 'point'), /0 to 50 km/);
});

test('an area offers −5 … +50 km with None; a line and a point start at +1 km, with no None', () => {
  assert.deepEqual(bufferStops('polygon'), [-5, -2, -1, 0, 1, 2, 5, 10, 25, 50]);
  assert.deepEqual(bufferStops('line'), [0.5, 1, 2, 5, 10, 25, 50]);
  assert.deepEqual(bufferStops('point'), [0.5, 1, 2, 5, 10, 25, 50]);
  assert.equal(bufferStart('polygon'), 0);
  assert.equal(bufferStart('line'), 1);
  assert.equal(bufferStart('point'), 1);
});
