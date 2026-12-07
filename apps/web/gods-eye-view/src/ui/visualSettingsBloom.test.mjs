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
import { BLOOM_INTENSITY_ON_DEFAULT } from '../bloom.js';

async function visualSettings(t) {
  const { VisualSettings } = await import('./visualSettings.js');
  const priorDocument = globalThis.document;
  globalThis.document = {
    documentElement: { dataset: {} },
    getElementById: () => null,
  };
  t.after(() => {
    globalThis.document = priorDocument;
  });
  const owner = new VisualSettings({
    viewer: { scene: { fog: { enabled: false } } },
    elements: {},
    operations: {},
    services: {
      governorRequestRender() {},
      holdContinuousRender() {},
      releaseContinuousRender() {},
    },
    readDataManager: () => ({ setLayerParams() {} }),
    readShareLinks: () => null,
  });
  // The panel and share link are not under test here.
  owner._publishDisplay = () => {};
  owner._syncShareState = () => {};
  owner._layoutRightPanels = () => {};
  t.after(() => owner.destroy());
  return owner;
}

test('turning bloom on with no strength gives it a visible one', async (t) => {
  const owner = await visualSettings(t);
  assert.equal(owner.bloomIntensityPct, 0, 'bloom starts at zero');
  const result = owner.setBloom({ enabled: true });
  assert.equal(result.ok, true);
  assert.deepEqual(result.bloom, {
    enabled: true,
    intensityPct: BLOOM_INTENSITY_ON_DEFAULT,
  });
  assert.ok(BLOOM_INTENSITY_ON_DEFAULT > 0);
});

test('turning bloom on keeps a strength already set or asked for', async (t) => {
  const owner = await visualSettings(t);
  owner.setBloom({ intensityPct: 40 });
  assert.equal(owner.setBloom({ enabled: true }).bloom.intensityPct, 40);
  owner.setBloom({ enabled: false });
  assert.equal(owner.bloomIntensityPct, 40, 'turning off keeps the strength');
  assert.equal(
    owner.setBloom({ enabled: true, intensityPct: 150 }).bloom.intensityPct,
    150,
  );
});

test('an explicit zero strength is kept', async (t) => {
  const owner = await visualSettings(t);
  assert.equal(
    owner.setBloom({ enabled: true, intensityPct: 0 }).bloom.intensityPct,
    0,
  );
});
