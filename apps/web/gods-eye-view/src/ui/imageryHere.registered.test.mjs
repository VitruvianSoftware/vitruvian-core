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

// A satellite an app registered in a family Recent Imagery has no product
// for: Imaging passes offers no Image for it, and a pass pick resolves to
// nothing instead of throwing.
import { afterEach, test } from 'node:test';
import assert from 'node:assert/strict';

import {
  registerRecentImageryExtensions,
  resetRecentImageryExtensionsForTests,
} from '../layers/recentImagery/extensions.js';
import { imageSatelliteByNorad } from '../data/archiveSatellites.js';
import { passPickParams } from './imageryHere.js';

afterEach(() => resetRecentImageryExtensionsForTests());

const registerRadar = () =>
  registerRecentImageryExtensions({
    satellites: {
      X1A: { name: 'Test-1A', norad: 99001, family: 'radar', code: 'x1' },
    },
  });

test('a registered satellite without a product resolves no pass pick', () => {
  registerRadar();
  assert.equal(
    passPickParams({ satellite: 'X1A', day: '2026-12-01' }, null, 'auto'),
    null,
  );
  assert.ok(
    passPickParams({ satellite: 'L9', day: '2026-12-01' }, null, 'auto'),
  );
});

test('passes offer an image only for satellites with a product', () => {
  registerRadar();
  assert.equal(imageSatelliteByNorad(99001), null);
  assert.equal(imageSatelliteByNorad(49260), 'L9');
  assert.equal(imageSatelliteByNorad(54234), 'N21');
});
