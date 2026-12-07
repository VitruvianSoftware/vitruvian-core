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
import { createTerrainHeights } from './terrainHeights.js';

test('a failed later chunk does not overwrite the measured height across the prime meridian', async () => {
  const calls = [];
  const source = {
    async getHeights(chunk) {
      calls.push(chunk.length);
      if (calls.length === 1) return chunk.map(() => ({ ellipsoid: 125 }));
      const error = new Error('429');
      error.status = 429;
      throw error;
    },
  };
  const terrain = createTerrainHeights({ source });
  const coords = [{ lat: 51.48, lon: -0.000001 }];
  for (let i = 1; i <= 63; i += 1) coords.push({ lat: 51.48, lon: i });
  coords.push({ lat: 51.48, lon: 0.000001 });
  const rows = await terrain.resolveEllipsoidalGround(coords);
  assert.deepEqual(rows[0], { ellipsoid: 125, source: 'reearth' });
  assert.equal(terrain.cachedRealEllipsoidalGround(51.48, -0.000001), 125);
  assert.deepEqual(calls, [64]);
  assert.deepEqual(rows[64], { ellipsoid: 125, source: 'reearth' });
  assert.equal(terrain.cachedRealEllipsoidalGround(51.48, 0.000001), 125);
});
