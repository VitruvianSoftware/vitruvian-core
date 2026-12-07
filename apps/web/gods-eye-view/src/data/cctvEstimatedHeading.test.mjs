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
import cctvLayer, { _setCctvCoverageStateForTest } from './cctv.js';
import { isHeadingEstimated } from '../layers/cctv/headingConfidence.js';

test('a hash-derived bearing reaches the card qualified as estimated, or not at all', (t) => {
  t.after(() => _setCctvCoverageStateForTest({ enabled: false }));
  const camera = { id: 'tw-1', name: 'Taipei 1', provider: 'Taiwan', feedType: 'image', headingDeg: 194, headingConfidence: 'low', fovDeg: 60, rangeM: 300, frameRefreshMs: 15_000 };
  _setCctvCoverageStateForTest({ records: [{ camera }] });
  assert.equal(isHeadingEstimated(camera), true, 'the HUD and wireframe treat it as estimated');
  const details = cctvLayer.cameraDetails('tw-1');
  assert.ok(details.headingDeg === null || details.headingEstimated === true, 'the card must not get an unqualified bearing');
});

test('a provider-supplied bearing stays a known facing', (t) => {
  t.after(() => _setCctvCoverageStateForTest({ enabled: false }));
  _setCctvCoverageStateForTest({ records: [{ camera: { id: 'atx-1', name: 'Lamar', headingDeg: 194, headingConfidence: 'high' } }] });
  const details = cctvLayer.cameraDetails('atx-1');
  assert.equal(details.headingDeg, 194);
  assert.notEqual(details.headingEstimated, true);
});
