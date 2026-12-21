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
  getKeyholeFadeTuning,
  keyholeLabelAlphaAt,
  keyholeLabelAlphaFromGeometry,
  setKeyholeFadeTuning,
} from './celestialRing.js';
import { keyholeFadeAlpha, keyholeFadeAlphaAt } from './keyholeFade.js';

const geometry = { centerX: 500, centerY: 400, radius: 300, featherPx: 40 };
const points = [
  [500, 400],
  [800, 400],
  [810, 400],
  [839.9, 400],
  [841, 400],
  [Number.NaN, 0],
];

test('the pure fade is the tuned one given the tuned outside opacity', () => {
  const saved = getKeyholeFadeTuning();
  try {
    for (const outside of [0.01, 0.3, 1]) {
      setKeyholeFadeTuning({ outsideOpacity: outside });
      const slots = new Float64Array(3);
      const pure = new Float64Array(3);
      for (const [x, y] of points) {
        assert.equal(
          keyholeFadeAlpha(x, y, geometry, outside),
          keyholeLabelAlphaFromGeometry(x, y, geometry),
        );
        slots[0] = pure[0] = x;
        slots[1] = pure[1] = y;
        keyholeLabelAlphaAt(geometry, slots);
        keyholeFadeAlphaAt(geometry, pure, outside);
        assert.equal(pure[2], slots[2]);
        assert.equal(pure[2], keyholeFadeAlpha(x, y, geometry, outside));
      }
    }
  } finally {
    setKeyholeFadeTuning(saved);
  }
});

test('opaque inside, the outside opacity past the feather, 0 with no keyhole', () => {
  assert.equal(keyholeFadeAlpha(500, 400, geometry, 0.2), 1);
  assert.equal(keyholeFadeAlpha(900, 400, geometry, 0.2), 0.2);
  assert.equal(keyholeFadeAlpha(820, 400, geometry, 0.2), 1 - 0.8 * 0.5);
  assert.equal(keyholeFadeAlpha(0, 0, { ...geometry, radius: 0 }, 0.2), 0);
});
