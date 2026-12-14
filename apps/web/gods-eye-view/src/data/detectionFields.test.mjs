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
import { readFileSync } from 'node:fs';
import { declareDetectionFields } from './detectionFields.js';

const declared = () => {
  const object = {};
  declareDetectionFields(object);
  return Object.keys(object);
};

test('it declares every field detection writes on a layer object, each unwritten', () => {
  const source = readFileSync(
    new URL('./detection.js', import.meta.url),
    'utf8',
  );
  // Detection's names for a layer's object: `obj`, `item`, `tracked`.
  const written = new Set(
    [...source.matchAll(/\b(?:obj|item|tracked)\.(_[A-Za-z]+) =\s/g)].map(
      (m) => m[1],
    ),
  );
  assert.deepEqual([...written].sort(), [...declared()].sort());
  const object = {};
  declareDetectionFields(object);
  for (const value of Object.values(object)) assert.equal(value, undefined);
});
