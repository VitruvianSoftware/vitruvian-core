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
import { declareDetectionFields } from '../data/detectionFields.js';

const declared = () => {
  const object = {};
  declareDetectionFields(object);
  return Object.keys(object);
};

/**
 * Assert a layer's detection object is one shape: the same fields in the
 * same order after a pass as before it, detection's among them.
 * @param {object} object What one pass gave.
 * @param {() => object} again The next pass, after what it reads changed.
 */
export function assertOneShape(object, again) {
  const keys = Object.keys(object);
  for (const name of declared()) assert.ok(keys.includes(name), name);
  const next = again();
  assert.equal(next, object, 'the same kept object');
  assert.deepEqual(Object.keys(next), keys);
}
