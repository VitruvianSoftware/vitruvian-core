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
import { createRecentImageryRenderer } from './rendering.js';
import { BOX } from './testDoubles.mjs';

test('a same-day S2 refresh with a new scene list reaches the live tile callback', async () => {
  const sent = [];
  const cog = {
    tile: async (req) => {
      sent.push(req.scenes.map((s) => s.id));
      return { bytes: null, drawn: false };
    },
  };
  const renderer = createRecentImageryRenderer({
    cog,
    tileTemplate: () => 'x',
    creditFor: () => 'c',
  });
  const layers = [];
  const globe = {
    imagery: {
      add: (spec) => {
        const layer = { spec, remove() {} };
        layers.push(layer);
        return layer;
      },
      list: () => layers,
    },
  };
  renderer.rebind({ kind: 'globe', globe });
  const day = (ids) => ({
    key: 'S2:2026-11-20',
    product: 'S2',
    day: '2026-11-20',
    granules: ids.map((id) => ({ id })),
  });
  renderer.showSlot('a', day(['A']), BOX, {});
  renderer.showSlot('a', day(['A', 'B']), BOX, {});
  await layers.at(-1).spec.fetchTile({ tile: { x: 0, y: 0, level: 10 } });
  assert.deepEqual(sent.at(-1), ['A', 'B']);
});
