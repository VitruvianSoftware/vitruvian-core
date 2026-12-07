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
import { createCameraFraming } from './cameraFraming.js';
import {
  beginDeferredNavigation,
  reassertNavigationHandoff,
} from '../../navigationPolicy.js';

test('a Street Level city flight releases the current camera owner before flying', () => {
  const calls = [];
  let generation = 0;
  let following = 'satellite 25544';
  const navigation = {
    // The shell's deferred begin: stamp only (navigationController._beginDeferredNavigation).
    begin: (noun) =>
      beginDeferredNavigation({
        noun,
        stamp: () => (calls.push('stamp'), ++generation),
      }),
    // The shell's reassert: releases the follow owner when granted.
    reassert: (g) =>
      reassertNavigationHandoff({
        generation: g,
        currentGeneration: generation,
        release: () => {
          calls.push('release');
          following = null;
        },
      }),
  };
  const framing = createCameraFraming({ state: {} });
  framing.attachNavigation(navigation);
  framing.runFlight(() => calls.push(`fly (following: ${following})`));
  assert.deepEqual(calls, ['stamp', 'release', 'fly (following: null)']);
});

test('a refused handoff produces no city flight', () => {
  const framing = createCameraFraming({ state: {} });
  framing.attachNavigation({ begin: () => false, reassert: () => false });
  let flown = false;
  framing.runFlight(() => (flown = true));
  assert.equal(flown, false);
});
