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

import { onAqiPeriods } from '../../testSupport/airQualityViewer.mjs';
import assert from 'node:assert/strict';
import test from 'node:test';
import { createAirQualityLayer } from './index.js';
import { bindFakeDraw } from '../../testSupport/fakeDrawPort.mjs';

test('pending first read near a border station does not claim absence', async () => {
  const viewer = {};
  bindFakeDraw(viewer);
  let resolve;
  const layer = createAirQualityLayer({
    source: {
      definitions: [
        {
          id: 'regional',
          title: 'Regional',
          network: 'Regional',
          parameters: ['PM2.5'],
        },
      ],
      getSnapshot: () =>
        new Promise((r) => {
          resolve = r;
        }),
    },
    overlayHost: { setEntries() {}, setVisible() {}, clearSource() {} },
  });
  layer.init(viewer);
  layer.enable();
  const pending = layer.update();
  const dearborn = [42.322, -83.176];
  const found = layer.getValueAt(...dearborn);
  await new Promise(setImmediate);
  resolve(
    onAqiPeriods([
      {
        id: 'regional:Windsor',
        provider: 'regional',
        parameter: 'PM2.5',
        units: 'µg/m³',
        kind: 'observation',
        averagingMinutes: 60,
        value: 2,

        stationId: 'W',
        name: 'Windsor',
        zone: 'o',
        lat: 42.3,
        lon: -83.03,
        observedMs: Date.now(),
      },
    ]),
  );
  await pending;
  assert.equal(found, null);
  assert.equal(layer.getValueAt(...dearborn).value, 'US AQI 11 · Good');
  layer.destroy();
});
