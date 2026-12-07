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

test('a video-only camera with no still path reports no still refresh', (t) => {
  t.after(() => _setCctvCoverageStateForTest({ enabled: false }));
  _setCctvCoverageStateForTest({
    records: [
      {
        camera: {
          id: 'de-1',
          name: 'DelDOT 1',
          feedType: 'hls',
          hasSnapshot: false,
          headingDeg: 10,
          frameRefreshMs: Number.NaN,
        },
      },
      {
        camera: {
          id: 'hybrid',
          feedType: 'hls',
          hasSnapshot: true,
          frameRefreshMs: 30_000,
        },
      },
      {
        camera: {
          id: 'atx-1',
          name: 'Lamar',
          feedType: 'image',
          headingDeg: 10,
          frameRefreshMs: 15_000,
        },
      },
    ],
  });
  assert.equal(
    cctvLayer.cameraDetails('de-1').refreshMs,
    null,
    'no still frames, no still refresh',
  );
  assert.equal(cctvLayer.cameraDetails('hybrid').refreshMs, 30_000);
  assert.equal(
    cctvLayer.cameraDetails('atx-1').refreshMs,
    15_000,
    'a still camera keeps its interval',
  );
});
