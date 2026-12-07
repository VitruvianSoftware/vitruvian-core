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
import { aircraftOverheadTest, overheadFold } from './inspectorOverhead.js';

test('aircraft enter at 10 degrees and remain until they drop under 8', () => {
  const overhead = aircraftOverheadTest({ lat: 0, lon: 0 });
  const at = { lat: 0, lon: 0.05 };
  assert.equal(overhead(at, 1100, false), true);
  assert.equal(overhead(at, 900, false), false);
  assert.equal(overhead(at, 900, true), true);
  assert.equal(overhead(at, 700, true), false);
  assert.equal(overhead(at, null, true), false);
});

test('a folded Flights card keeps counting overhead aircraft beside a Beyond row', () => {
  const overhead = { count: 1, items: [{ id: 'o1' }] };
  const alone = overheadFold({ count: 0, overhead });
  assert.equal(alone.count, 1);
  assert.equal(alone.overheadOnly, true);
  const both = overheadFold({ count: 2, overhead });
  assert.equal(both.count, 3);
  assert.equal(both.both, true);
});
