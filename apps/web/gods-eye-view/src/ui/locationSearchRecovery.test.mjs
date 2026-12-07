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
import { NavigationController } from './navigationController.js';
import { LocationNavigation } from './locationNavigation.js';

function settle() {
  const asked = [];
  const owner = {
    _activeLocationSearchGeneration: 4,
    settleSearch: (settled) => asked.push(settled),
  };
  NavigationController.prototype._settleLocationSearchUi.call(owner, 4);
  return { owner, asked };
}

test('a settled search settles the presentation once', () => {
  const { owner, asked } = settle();
  assert.equal(owner._activeLocationSearchGeneration, null);
  assert.equal(asked.length, 1);
  NavigationController.prototype._settleLocationSearchUi.call(owner, 4);
  assert.equal(asked.length, 1);
});

function navigation() {
  // The Omnibar renders the error from the controls' published view
  // (src/ui/commandDock.test.mjs).
  const errors = [];
  const settled = [];
  const toasts = [];
  const owner = {
    _disposed: false,
    _locationControls: { setSearchError: (message) => errors.push(message) },
    _activeLocationSearchGeneration: null,
    _settleLocationSearchUi: (generation) => settled.push(generation),
    _showToast: (message) => toasts.push(message),
    _setLocationSearchError:
      LocationNavigation.prototype._setLocationSearchError,
  };
  const handle = (status, type) =>
    LocationNavigation.prototype._handleLocationSearchState.call(
      owner,
      { status, query: 'Pariss' },
      { type, generation: 7 },
    );
  return { owner, errors, settled, toasts, handle };
}

for (const [status, text] of [
  ['missing', 'Location not found'],
  ['failed', 'Search failed'],
]) {
  test(`a ${status} search announces a lasting error in the Omnibar instead of a toast`, () => {
    const n = navigation();
    n.handle('searching', 'started');
    n.handle(status, status);
    n.handle(status, 'settled');
    assert.match(n.errors.at(-1), new RegExp(`^${text}\\. `));
    assert.deepEqual(n.settled, [7]);
    assert.deepEqual(n.toasts, []);
    n.handle('searching', 'started');
    assert.equal(n.errors.at(-1), null);
  });
}
