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
import { createTileCache } from './tileCache.js';

test('coverage tiles are kept for a while: panning back loads nothing again', async () => {
  let now = 0;
  const asked = [];
  const tiles = createTileCache({
    load: async (tile) => {
      asked.push(`${tile.z}/${tile.x}/${tile.y}`);
      return { sequences: [] };
    },
    size: 2,
    ttlMs: 1000,
    now: () => now,
  });
  const a = { x: 1, y: 2, z: 14 };
  const b = { x: 2, y: 2, z: 14 };
  const c = { x: 3, y: 2, z: 14 };
  const first = await tiles.get(a, {});
  assert.equal(await tiles.get(a, {}), first, 'the same decoded tile');
  await tiles.get(b, {});
  await tiles.get(c, {});
  await tiles.get(a, {});
  assert.deepEqual(
    asked,
    ['14/1/2', '14/2/2', '14/3/2', '14/1/2'],
    'oldest dropped',
  );
  now = 2000;
  await tiles.get(a, {});
  assert.equal(asked.length, 5, 'stale after the TTL');
  // The same x/y at another zoom is another tile.
  await tiles.get({ ...a, z: 13 }, {});
  assert.deepEqual(asked.at(-1), '13/1/2');
  assert.equal(asked.length, 6);
  // A failed load is not kept.
  const failing = createTileCache({
    load: async () => {
      throw new Error('KartaView did not answer in time — try again');
    },
    size: 2,
    ttlMs: 1000,
  });
  await assert.rejects(failing.get(a, {}), /did not answer/);
});
