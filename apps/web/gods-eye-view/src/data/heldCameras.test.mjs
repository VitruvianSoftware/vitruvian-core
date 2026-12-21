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
import { addHeldCameraSource, heldCameraIds } from './heldCameras.js';

test('cameras in use are named by every source until it is removed; a failing source holds nothing', () => {
  let docked = 'a';
  const removeDock = addHeldCameraSource(() => (docked ? [docked] : []));
  const removePins = addHeldCameraSource(() => ['b', 'a']);
  const removeBroken = addHeldCameraSource(() => {
    throw new Error('gone');
  });
  assert.deepEqual([...heldCameraIds()].sort(), ['a', 'b']);
  docked = '';
  removePins();
  assert.deepEqual([...heldCameraIds()], []);
  docked = 'c';
  assert.deepEqual([...heldCameraIds()], ['c']);
  removeDock();
  removeBroken();
  assert.deepEqual([...heldCameraIds()], []);
});
