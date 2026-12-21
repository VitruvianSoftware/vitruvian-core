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
import { ageUnit } from './ageUnit.js';

test('an age counts down to its largest whole unit', () => {
  assert.deepEqual(ageUnit(0), { count: 1, unit: 's' });
  assert.deepEqual(ageUnit(59_999), { count: 59, unit: 's' });
  assert.deepEqual(ageUnit(60_000), { count: 1, unit: 'm' });
  assert.deepEqual(ageUnit(3_599_999), { count: 59, unit: 'm' });
  assert.deepEqual(ageUnit(3_600_000), { count: 1, unit: 'h' });
  assert.deepEqual(ageUnit(47.9 * 3_600_000), { count: 47, unit: 'h' });
  assert.deepEqual(ageUnit(48 * 3_600_000), { count: 2, unit: 'd' });
});

test('an age is never under one second and is null when unknown', () => {
  assert.deepEqual(ageUnit(-5_000), { count: 1, unit: 's' });
  assert.equal(ageUnit(Number.NaN), null);
  assert.equal(ageUnit(undefined), null);
  assert.equal(ageUnit(Infinity), null);
});
