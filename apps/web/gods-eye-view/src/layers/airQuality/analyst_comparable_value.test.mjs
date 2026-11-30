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
import { mapAnalystRecord } from './model.js';

test('a value without units is not exported as a comparable analyst value', () => {
  const unitless = mapAnalystRecord({
    kind: 'observation',
    provider: 'national',
    parameter: 'PM2.5',
    value: 123,
    units: null,
  });
  // Not sorted or thresholded beside µg/m³ values.
  assert.equal(unitless.value, null);
});

test('a flagged hourly value is not exported as a comparable analyst value', () => {
  const flagged = mapAnalystRecord({
    kind: 'observation',
    provider: 'openaq',
    parameter: 'PM2.5',
    value: 500,
    units: 'µg/m³',
    qualityFlagged: true,
    assessment: {
      reason:
        'The source flagged this measurement; no health category is assigned.',
    },
  });
  // Now: value 500 (µg/m³), so it wins an analyst maximum.
  assert.equal(flagged.value, null);
});
