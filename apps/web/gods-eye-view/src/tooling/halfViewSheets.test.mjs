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
import { halfPath, halve } from '../../scripts/half-view-sheets.mjs';

test('a sheet’s half-size copy is written beside it, never over it', () => {
  assert.equal(
    halfPath('public/sprites/aircraft-views.webp'),
    'public/sprites/aircraft-views-half.webp',
  );
  for (const file of [
    'public/sprites/aircraft-views.png',
    'public/sprites/aircraft-views.WEBP',
    'public/sprites/aircraft-views.webp.bak',
    'public/sprites/aircraft-views',
  ])
    assert.throws(() => halfPath(file), /is not a \.webp view sheet/);
});

test('each texel of the copy is its 2 × 2 block, colour averaged by alpha', () => {
  // One 2 × 2 block: two opaque texels, one half-transparent, one clear.
  const block = Uint8Array.from([
    ...[200, 100, 0, 255],
    ...[100, 50, 10, 255],
    ...[0, 0, 255, 128],
    ...[255, 255, 255, 0],
  ]);
  // A clear block keeps black.
  const clear = new Uint8Array(16).fill(0);
  clear.set([255, 255, 255, 0], 0);
  const data = Buffer.alloc(4 * 4 * 2);
  // Rows of the 4 × 2 image: block's top row, clear's top row, then bottoms.
  data.set(block.subarray(0, 8), 0);
  data.set(clear.subarray(0, 8), 8);
  data.set(block.subarray(8, 16), 16);
  data.set(clear.subarray(8, 16), 24);
  const half = halve({ data, width: 4, height: 2 });
  assert.deepEqual([half.width, half.height], [2, 1]);
  const alpha = 255 + 255 + 128;
  assert.deepEqual(
    [...half.data],
    [
      Math.round((200 * 255 + 100 * 255) / alpha),
      Math.round((100 * 255 + 50 * 255) / alpha),
      Math.round((10 * 255 + 255 * 128) / alpha),
      Math.round(alpha / 4),
      ...[0, 0, 0, 0],
    ],
  );
  assert.throws(
    () => halve({ data: Buffer.alloc(12), width: 3, height: 1 }),
    /not even/,
  );
});
