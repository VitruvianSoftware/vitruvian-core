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

// The Data Layers action of suggested layers reads the same on every card.
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const PANELS = new URL('./views/panels/', import.meta.url);

test('every suggested layers block keeps the one Data Layers action label', () => {
  for (const name of [
    'PlaceDetails.vue',
    'EntityCard.vue',
    'ViewContext.vue',
  ]) {
    const source = readFileSync(new URL(name, PANELS), 'utf8');
    for (const [tag] of source.matchAll(/<SuggestedLayers\b[^>]*>/g))
      assert.doesNotMatch(tag, /action-label/, name);
  }
  const own = readFileSync(new URL('SuggestedLayers.vue', PANELS), 'utf8');
  assert.doesNotMatch(own, /actionLabel/);
});
