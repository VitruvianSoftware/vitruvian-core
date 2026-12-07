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
import { createApplicationRecentImagery } from './recentImagery.js';

test('the application offers 10 m only for a source with a COG client', () => {
  const source = {
    search: async () => ({ candidates: [], errors: [] }),
    getThumbnail: async () => new Response(null),
    getTileTemplate: () => '',
  };
  const without = createApplicationRecentImagery({ source });
  const withCog = createApplicationRecentImagery({
    source: {
      ...source,
      cog: { tile: async () => ({ bytes: null, drawn: false }) },
    },
  });
  const ids = (layer) =>
    layer.getRowControls().segmented.options.map((o) => o.id);
  assert.deepEqual(ids(without), ['detail-30m', 'detail-250m']);
  assert.deepEqual(ids(withCog), ['detail-10m', 'detail-30m', 'detail-250m']);
  without.destroy();
  withCog.destroy();
});
