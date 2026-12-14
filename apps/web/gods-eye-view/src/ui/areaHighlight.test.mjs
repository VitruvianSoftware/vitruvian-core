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

// src/ui/areaHighlight.test.mjs — the open imported area on the map: its
// fill and a thick outline in the selection colour, one at a time, gone when
// the page closes.
import test from 'node:test';
import assert from 'node:assert/strict';
import { bindFakeDraw } from '../testSupport/fakeDrawPort.mjs';
import { createAreaHighlight } from './areaHighlight.js';

const SQUARE = {
  type: 'Polygon',
  coordinates: [
    [
      [4, 51],
      [4.1, 51],
      [4.1, 51.1],
      [4, 51.1],
      [4, 51],
    ],
  ],
};

test('the open feature is highlighted once', (t) => {
  const viewer = {};
  const { draw, unbind } = bindFakeDraw(viewer);
  t.after(unbind);
  const highlight = createAreaHighlight(viewer);
  highlight.show(SQUARE);
  highlight.show(SQUARE);
  const shapes = [...draw.set('areas:selected:shapes').items.values()];
  const lines = [...draw.set('areas:selected:lines').items.values()];
  assert.equal(shapes.length, 1, 'one fill, not two');
  assert.deepEqual(shapes[0].fill, [0, 212 / 255, 1, 0.22]);
  assert.equal(shapes[0].height, 'clampGround');
  assert.equal(shapes[0].geometry.rings[0].length, 5);
  assert.equal(lines.length, 1, 'its outline');
  assert.equal(lines[0].widthPx, 3);
  assert.deepEqual(lines[0].style.color, [0, 212 / 255, 1, 1]);
  assert.equal(lines[0].mode, 'draped');
  highlight.show({
    type: 'MultiLineString',
    coordinates: [
      [
        [0, 0],
        [1, 1],
      ],
      [
        [2, 2],
        [3, 3],
      ],
    ],
  });
  assert.equal(draw.set('areas:selected:shapes').items.size, 0);
  assert.equal(draw.set('areas:selected:lines').items.size, 2);
  highlight.show(null);
  assert.equal(draw.set('areas:selected:lines').items.size, 0);
  highlight.destroy();
  assert.equal(draw.set('areas:selected:lines'), undefined);
  assert.equal(draw.set('areas:selected:shapes'), undefined);
});

test('a click goes through the highlight to the feature under it', (t) => {
  const viewer = {};
  const { draw, unbind } = bindFakeDraw(viewer);
  t.after(unbind);
  createAreaHighlight(viewer).show(SQUARE);
  assert.equal(draw.set('areas:selected:shapes').spec.pickable, false);
  assert.equal(draw.set('areas:selected:lines').spec.pickable, false);
});
