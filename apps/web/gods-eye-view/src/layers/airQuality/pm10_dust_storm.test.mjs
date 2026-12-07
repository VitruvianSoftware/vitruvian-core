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
import { stationIndex } from './usAqi.js';
import { interpretHourly } from './interpretation.js';

test('a dust-storm PM10 hour (8000 µg/m³) rates Hazardous, not implausible', () => {
  const r = stationIndex({ values: { pm10: 8000, no2: 30 } });
  // Now: PM10 excluded as 'implausible', NO2 leads with AQI 14 (Good).
  assert.equal(r.aqi?.leading, 'pm10');
  assert.ok(r.aqi.index > 500);
  const hour = interpretHourly({
    parameter: 'PM10',
    value: 8000,
    units: 'µg/m³',
    averagingMinutes: 60,
  });
  assert.equal(hour.assessment.label, 'Extremely poor');
});
