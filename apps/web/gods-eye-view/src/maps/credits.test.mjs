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

import { bindRenderer } from '../render/rendererOf.js';
import { createMapCredits } from './credits.js';

function viewerWithCredits() {
  const credits = new Set();
  const viewer = {};
  bindRenderer(viewer, {
    credits: {
      addStatic(credit) {
        credits.add(credit);
        return () => credits.delete(credit);
      },
    },
  });
  return { viewer, credits };
}

test("a map source's own credit is listed in Data attribution while it is shown, never on the map", () => {
  const { viewer, credits } = viewerWithCredits();
  const mapCredits = createMapCredits(viewer);
  mapCredits.show('<a href="https://example.com/maps">Example Maps</a>');
  assert.deepEqual(
    [...credits],
    [{ text: 'Example Maps', href: 'https://example.com/maps', inline: false }],
  );
  mapCredits.show(null);
  assert.equal(credits.size, 0);
  mapCredits.destroy();
});
