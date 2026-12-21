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
import { noteGrounded } from './policy.js';

function contact() {
  const retired = [];
  const state = { _grounded: new Set(), _floorPinned: new Set() };
  const motion = {
    _retireDisplayFloorState: (id, ms) => retired.push([id, ms]),
  };
  return { state, motion, retired };
}

test('a contact that leaves the ground retires its display floor as of the time given', () => {
  const { state, motion, retired } = contact();
  noteGrounded(state, motion, 'abc123', true);
  state._floorPinned.add('abc123');
  noteGrounded(state, motion, 'abc123', false, 1_700_000_000_000);
  assert.deepEqual(retired, [['abc123', 1_700_000_000_000]]);
  assert.equal(state._grounded.has('abc123'), false);
  assert.equal(state._floorPinned.has('abc123'), false);
});

test('with no time given it is retired as of now, and only once', () => {
  const { state, motion, retired } = contact();
  noteGrounded(state, motion, 'abc123', true);
  const realNow = Date.now;
  Date.now = () => 1_700_000_000_500;
  try {
    noteGrounded(state, motion, 'abc123', false);
    noteGrounded(state, motion, 'abc123', false);
  } finally {
    Date.now = realNow;
  }
  assert.deepEqual(retired, [['abc123', 1_700_000_000_500]]);
});
