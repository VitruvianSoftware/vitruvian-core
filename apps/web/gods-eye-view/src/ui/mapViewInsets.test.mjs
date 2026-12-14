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

import { mapViewInsets } from './mapViewInsets.js';

const panel = (left, top, width, height, style = {}) => ({
  style: { display: 'block', visibility: 'visible', ...style },
  getBoundingClientRect: () => ({
    left,
    top,
    width,
    height,
    right: left + width,
    bottom: top + height,
  }),
});

const docWith = (panels) => ({
  querySelectorAll: () => panels,
  defaultView: { getComputedStyle: (element) => element.style },
});

const canvas = { left: 0, top: 0, right: 1600, bottom: 900 };

test('mapViewInsets counts each open panel against the edge cheapest to keep clear of', () => {
  const insets = mapViewInsets(
    canvas,
    docWith([
      panel(8, 60, 360, 800), // left rail
      panel(1220, 60, 372, 820), // Context on the right
      panel(650, 820, 300, 64), // voice dock along the bottom
    ]),
  );
  assert.deepEqual(insets, { left: 368, right: 380, top: 0, bottom: 80 });
});

test('a phone sheet counts against the bottom, not the side it nearly spans', () => {
  const phone = { left: 0, top: 0, right: 390, bottom: 844 };
  const insets = mapViewInsets(phone, docWith([panel(10, 280, 370, 496)]));
  assert.deepEqual(insets, { left: 0, right: 0, top: 0, bottom: 564 });
});

test('mapViewInsets skips hidden, empty and off-canvas panels', () => {
  const insets = mapViewInsets(
    canvas,
    docWith([
      panel(8, 60, 360, 800, { display: 'none' }),
      panel(8, 60, 360, 800, { visibility: 'hidden' }),
      panel(1220, 60, 0, 820),
      panel(1700, 60, 300, 800),
    ]),
  );
  assert.deepEqual(insets, { left: 0, right: 0, top: 0, bottom: 0 });
  assert.deepEqual(mapViewInsets(canvas, null), {
    left: 0,
    right: 0,
    top: 0,
    bottom: 0,
  });
});
