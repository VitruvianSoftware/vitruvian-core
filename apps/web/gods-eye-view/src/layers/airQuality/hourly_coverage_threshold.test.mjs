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
import { interpretHourly } from './interpretation.js';

const hour = (coveragePercent) =>
  interpretHourly({
    parameter: 'PM2.5',
    value: 20,
    units: 'µg/m³',
    averagingMinutes: 60,
    coveragePercent,
  });

test('an hour with 75 % or more coverage is rated; below stays unrated', () => {
  // Now: 83.3 and 75 give 'The hourly average is incomplete'.
  assert.equal(hour(83.3).assessment.label, 'Moderate');
  assert.equal(hour(75).assessment.label, 'Moderate');
  assert.equal(hour(74.9).assessment.label, undefined);
  assert.equal(hour(100).assessment.label, 'Moderate');
});
