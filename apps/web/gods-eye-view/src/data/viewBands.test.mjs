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
import { nextBand, viewBandIndex } from './viewBands.js';
import { inspectorViewTier } from '../ui/inspectorSpatialIndex.js';
import { nextBand as smartNextBand } from '../smartLayers/policy.js';

test('one band at every altitude for the HUD, Smart Layers and Context, through a dive and a climb', () => {
  const heights = [];
  for (let h = 20_000_000; h > 1_000; h *= 0.93) heights.push(h);
  for (let h = 1_000; h < 20_000_000; h *= 1.07) heights.push(h);
  let hud = null;
  let smart = null;
  let tier = null;
  for (const h of heights) {
    hud = nextBand(hud, h);
    smart = smartNextBand(smart, h);
    tier = inspectorViewTier({ heightM: h }, tier);
    assert.equal(smart, hud, `Smart Layers at ${Math.round(h)} m`);
    assert.equal(tier.band, hud, `Context at ${Math.round(h)} m`);
    assert.equal(tier.globe, hud === 0);
    assert.equal(tier.city, hud >= 5);
  }
});

test('nominal bands with no history', () => {
  assert.equal(viewBandIndex(20_000_000), 0);
  assert.equal(viewBandIndex(2_500_000), 1);
  assert.equal(viewBandIndex(9_000), 5);
  assert.equal(viewBandIndex(2_500), 6);
  assert.equal(nextBand(null, 2_500_000), 1);
});
