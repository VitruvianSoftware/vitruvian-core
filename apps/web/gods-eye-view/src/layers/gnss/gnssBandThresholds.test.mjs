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
import { gnssIntegrityLevel } from './records.js';

test('a score just under 2% stays low, and just over 10% stays high', () => {
  assert.equal(gnssIntegrityLevel(51, 2).percent, 1.96);
  assert.equal(gnssIntegrityLevel(209, 22).percent, 10.05);
  assert.equal(gnssIntegrityLevel(51, 2).level, 'low', '100*1/51 = 1.96%');
  assert.equal(gnssIntegrityLevel(101, 3).level, 'low', '100*2/101 = 1.98%');
  assert.equal(
    gnssIntegrityLevel(209, 22).level,
    'high',
    '100*21/209 = 10.048%',
  );
});

test('exact boundaries keep their bands (control)', () => {
  assert.equal(gnssIntegrityLevel(50, 2).level, 'medium', 'exactly 2%');
  assert.equal(
    gnssIntegrityLevel(10, 2).level,
    'medium',
    'exactly 10% is medium',
  );
});
