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
import { channelPixels } from './channels.js';

const pixels = (...values) => new Uint8ClampedArray(values);

test('grey r copies red into all channels', () => {
  const rgba = pixels(200, 10, 30, 255, 7, 90, 9, 255);
  channelPixels({ grey: 'r' }, rgba);
  assert.deepEqual([...rgba], [200, 200, 200, 255, 7, 7, 7, 255]);
  const green = pixels(200, 10, 30, 255);
  channelPixels({ grey: 'g' }, green);
  assert.deepEqual([...green], [10, 10, 10, 255]);
});

test('ratio maps equal channels to 128', () => {
  const rgba = pixels(90, 90, 0, 255, 255, 63, 0, 255, 63, 255, 0, 255);
  channelPixels({ ratio: ['r', 'g'] }, rgba);
  // log2(256 / 64) = 2 → 128 + 128 clamps to 255; the inverse to 0.
  assert.deepEqual([...rgba], [128, 128, 128, 255, 255, 255, 255, 255, 0, 0, 0, 255]);
});

test('transparent pixels stay transparent', () => {
  const rgba = pixels(200, 10, 30, 0);
  channelPixels({ grey: 'r' }, rgba);
  assert.deepEqual([...rgba], [200, 10, 30, 0]);
});
