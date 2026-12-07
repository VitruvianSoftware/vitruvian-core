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
import { cockpitLauncherFocusTarget } from './cockpitLauncherFocus.js';

const element = (shown) => ({ getClientRects: () => (shown ? [{}] : []) });

function doc(toggle, rail) {
  return {
    getElementById: (id) => (id === 'cockpit-radio-toggle-btn' ? toggle : null),
    querySelector: (selector) =>
      selector === '[data-cockpit-rail-item="radio"]' ? rail : null,
  };
}

test('a closed launcher returns focus to its shown toggle', () => {
  const toggle = element(true);
  assert.equal(
    cockpitLauncherFocusTarget(doc(toggle, element(false)), 'radio'),
    toggle,
  );
});

test('behind the desktop rail, focus goes to the rail item', () => {
  const rail = element(true);
  assert.equal(
    cockpitLauncherFocusTarget(doc(element(false), rail), 'radio'),
    rail,
  );
  const held = element(false);
  assert.equal(
    cockpitLauncherFocusTarget(doc(null, rail), 'radio', held),
    rail,
  );
});
