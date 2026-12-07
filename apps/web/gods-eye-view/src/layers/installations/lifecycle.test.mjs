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
import { createLifecycle } from './lifecycle.js';

test('enable restores cached installation markers and geometry before a refresh', () => {
  const noop = () => {};
  const viewer = { camera: {} };
  const state = {
    viewer,
    records: [{ id: 'base' }],
    recordById: new Map(),
  };
  let markersVisible = false;
  let drawnShown = false;
  const parts = {
    namedMarkers: {
      enable: () => {
        markersVisible = true;
      },
      sync: noop,
      hide: () => {
        markersVisible = false;
      },
    },
    rendering: {
      attach: noop,
      detach: noop,
      setShown: (shown) => {
        drawnShown = shown;
      },
    },
    viewport: { clearUnavailableRetry: noop },
    ingestion: { setInstallationStatus: noop },
  };
  const lifecycle = createLifecycle({
    state,
    services: {
      picking: { registerPickOwner: noop, unregisterPickOwner: noop },
      context: { clearSelectedEntityContextForLayer: noop },
    },
    parts,
    source: {},
  }).methods;
  try {
    for (let cycle = 0; cycle < 2; cycle++) {
      lifecycle.enable();
      assert.equal(drawnShown, true);
      assert.equal(markersVisible, true);
      lifecycle.disable();
      assert.equal(drawnShown, false);
      assert.equal(markersVisible, false);
    }
  } finally {
    lifecycle.disable();
  }
});
