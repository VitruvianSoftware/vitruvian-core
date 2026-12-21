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
import {
  createCyberSonarSampler,
  readCyberSonarSettings,
} from './cyberSonar.js';
import {
  CyberSonarSample,
  cyberSonarAt,
  cyberSonarLabel,
  cyberSonarSampleInto,
} from './cyberSonarSample.js';

const root = (dataset = {}) => ({ dataset });

test('the pure sample lights every point as the sampler does', () => {
  const sample = new CyberSonarSample();
  for (const dataset of [
    {},
    { cyberSonarOpacity: '50', cyberSonarSector: '40', cyberSonarRange: '80' },
  ]) {
    for (const now of [0, 1234, 4_999.5]) {
      const sampler = createCyberSonarSampler(1000, 800, now, root(dataset));
      cyberSonarSampleInto(
        sample,
        readCyberSonarSettings(root(dataset)),
        1000,
        800,
        now,
      );
      assert.equal(sample.floor, sampler.floor);
      assert.equal(sample.neutral, sampler.neutral);
      for (let x = -50; x <= 1050; x += 37)
        for (let y = -50; y <= 850; y += 41)
          assert.equal(cyberSonarAt(sample, x, y), sampler.at(x, y));
      assert.equal(cyberSonarAt(sample, Number.NaN, 5), 1);
      assert.equal(cyberSonarLabel(0.4), sampler.label(0.4));
    }
  }
});

test('a map with no area leaves every point lit', () => {
  const sample = cyberSonarSampleInto(
    new CyberSonarSample(),
    readCyberSonarSettings(root()),
    0,
    800,
    0,
  );
  assert.equal(cyberSonarAt(sample, 10, 10), 1);
});
