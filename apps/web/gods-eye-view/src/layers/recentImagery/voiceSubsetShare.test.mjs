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
import { createRecentImageryLayer } from './index.js';
import { fakeCatalog, fakeRenderer, fakeThumbnails } from './testDoubles.mjs';

const mk = () =>
  createRecentImageryLayer({
    catalog: fakeCatalog(),
    renderer: fakeRenderer(),
    thumbnails: fakeThumbnails(),
  });

test('an HLS-only or VIIRS-only selection round-trips its sources through getParams/setParams', () => {
  for (const sel of [
    { s2: false, hls: true, viirs: false },
    { s2: false, hls: false, viirs: true },
  ]) {
    const sender = mk();
    sender.setSources(sel);
    const recipient = mk();
    recipient.setParams(sender.getParams());
    assert.deepEqual(recipient.getSnapshot().sources, sel);
  }
});
