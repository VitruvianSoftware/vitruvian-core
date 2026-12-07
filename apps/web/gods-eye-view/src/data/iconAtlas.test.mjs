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
import { iconAtlas } from './iconAtlas.js';

test('an atlas slot is one per image and size, and has() agrees with slot()', () => {
  const url = `data:image/svg+xml;charset=utf-8,${'%3Csvg%3E'.repeat(400)}#slots`;
  const other = `${url}-other`;
  assert.equal(iconAtlas.has(url, 20), false);
  const small = iconAtlas.slot(url, 20);
  assert.equal(iconAtlas.has(url, 20), true);
  assert.equal(iconAtlas.slot(url, 20), small, 'the same image and size');
  // A copy of the URL, not the same string, finds it too.
  assert.equal(iconAtlas.slot(url.slice(0), 20), small);
  assert.equal(iconAtlas.has(url, 40), false, 'another size is another slot');
  const large = iconAtlas.slot(url, 40);
  assert.notEqual(large, small);
  assert.equal(iconAtlas.has(url, 40), true);
  assert.equal(
    iconAtlas.has(other, 20),
    false,
    'another image is another slot',
  );
  assert.notEqual(iconAtlas.slot(other, 20), small);
});
