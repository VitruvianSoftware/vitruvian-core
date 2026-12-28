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

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { bubbleLines, bubblePath, placeBubble } from './speechBubble.js';

test('a label is read as a name and one fact', () => {
  for (const [label, name, fact] of [
    ['Tokyo Skytree, 634 m', 'Tokyo Skytree', '634 m'],
    ['LX Factory · opened 2008', 'LX Factory', 'opened 2008'],
    ['برج خليفة، 828 م', 'برج خليفة', '828 م'],
    ['Port of Sines', 'Port of Sines', null],
    ['Hall of 1,000 columns', 'Hall of 1,000 columns', null],
  ])
    assert.deepEqual(bubbleLines(label), { name, fact });
  assert.equal(bubbleLines('x'.repeat(120)).name.length, 48);
});

test('the bubble stands above and right of the thing, or where there is room', () => {
  const size = { width: 160, height: 46 };
  const view = { width: 390 };
  assert.deepEqual(placeBubble({ x: 100, y: 300 }, size, view), { x: 120, y: 230 });
  assert.deepEqual(placeBubble({ x: 300, y: 300 }, size, view), { x: 120, y: 230 });
  assert.deepEqual(placeBubble({ x: 100, y: 40 }, size, view), { x: 120, y: 64 });
});

test('the tail points at the thing from the side that faces it', () => {
  const points = (tip) =>
    bubblePath(160, 46, tip)
      .match(/L -?[\d.]+ -?[\d.]+/g)
      .map((step) => step.slice(2).split(' ').map(Number));
  const has = (tip, test) => assert.ok(points(tip).some(test), JSON.stringify(tip));
  has({ x: -20, y: 70 }, ([x, y]) => x < 0 && y > 46);
  has({ x: 80, y: -30 }, ([, y]) => y < 0);
  has({ x: -30, y: 20 }, ([x, y]) => x < 0 && y > 0 && y < 46);
  has({ x: 200, y: 20 }, ([x]) => x > 160);
  assert.ok(points({ x: 80, y: 20 }).every(([x, y]) => x >= 0 && x <= 160 && y >= 0 && y <= 46));
});
