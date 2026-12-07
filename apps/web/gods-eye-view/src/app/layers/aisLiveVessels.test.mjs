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
import { vesselGround } from './aisLiveVessels.js';

test('vessels read water levels from the application terrain', () => {
  const terrain = {
    cachedRealEllipsoidalGround: () => 1,
    cachedRealOrthometricGround: () => 2,
    resolveEllipsoidalGround: async () => [],
  };
  const ground = vesselGround({ terrain, groundFloor: {} });
  assert.equal(
    ground.cachedRealEllipsoidalGround,
    terrain.cachedRealEllipsoidalGround,
  );
  assert.equal(
    ground.cachedRealOrthometricGround,
    terrain.cachedRealOrthometricGround,
  );
  assert.equal(
    ground.resolveEllipsoidalGround,
    terrain.resolveEllipsoidalGround,
  );
});

test('without surface services vessels stay on the geoid', () => {
  assert.equal(vesselGround(null), null);
  assert.equal(vesselGround({ terrain: {} }), null);
  assert.equal(
    vesselGround({ terrain: { cachedRealEllipsoidalGround() {} } }),
    null,
  );
});
