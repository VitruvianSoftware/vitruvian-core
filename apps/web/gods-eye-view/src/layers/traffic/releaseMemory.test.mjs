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
import { createLifecycle } from './lifecycle.js';
import { createState } from './state.js';

function fixture(source) {
  const state = createState({ source });
  const heat = [];
  const lifecycle = createLifecycle({
    state,
    parts: { rendering: { removeHeatLines: () => heat.push('removed') } },
    source,
  });
  return { state, heat, methods: lifecycle.methods };
}

test('a turned-off traffic layer releases its road tiles; one that is on keeps them', () => {
  const calls = [];
  const { state, heat, methods } = fixture({
    resetFlowTileCache: () => calls.push('flow'),
    releaseSharedRoadTiles: () => calls.push('shared roads'),
  });
  state._tileCache.set('a', { cacheBytes: 1 });
  state._count = 7;
  state._lastUpdate = 1;

  state._enabled = true;
  assert.equal(methods.releaseMemory(), false);
  assert.deepEqual(calls, []);
  assert.equal(state._tileCache.size, 1);

  state._enabled = false;
  assert.equal(methods.releaseMemory(), true);
  assert.deepEqual(calls, ['flow', 'shared roads']);
  assert.deepEqual(heat, ['removed']);
  assert.equal(state._tileCache.size, 0);
  assert.equal(state._count, 0);
  assert.equal(state._lastUpdate, null);
});

test('a road source that offers no shared tile release still releases the rest', () => {
  const calls = [];
  const { state, methods } = fixture({
    resetFlowTileCache: () => calls.push('flow'),
  });
  state._tileCache.set('a', { cacheBytes: 1 });
  assert.equal(methods.releaseMemory(), true);
  assert.deepEqual(calls, ['flow']);
  assert.equal(state._tileCache.size, 0);
});
