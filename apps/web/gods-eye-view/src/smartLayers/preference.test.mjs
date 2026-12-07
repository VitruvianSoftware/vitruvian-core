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
import {
  SMART_LAYERS_STORAGE_KEY,
  readSmartLayersEnabled,
  writeSmartLayersEnabled,
} from './preference.js';

function memoryStorage(initial = {}) {
  const map = new Map(Object.entries(initial));
  return {
    getItem: (key) => (map.has(key) ? map.get(key) : null),
    setItem: (key, value) => map.set(key, String(value)),
    map,
  };
}

test('absent preference defaults to enabled', () => {
  const storage = memoryStorage();
  assert.equal(readSmartLayersEnabled(storage), true);
});

test('stored 0 disables Smart Layers and stored 1 enables it', () => {
  const storage = memoryStorage({ [SMART_LAYERS_STORAGE_KEY]: '0' });
  assert.equal(readSmartLayersEnabled(storage), false);
  writeSmartLayersEnabled(true, storage);
  assert.equal(storage.map.get(SMART_LAYERS_STORAGE_KEY), '1');
  assert.equal(readSmartLayersEnabled(storage), true);
  writeSmartLayersEnabled(false, storage);
  assert.equal(storage.map.get(SMART_LAYERS_STORAGE_KEY), '0');
  assert.equal(readSmartLayersEnabled(storage), false);
});

test('a throwing storage defaults to enabled and swallows write errors', () => {
  const broken = {
    getItem() {
      throw new Error('blocked');
    },
    setItem() {
      throw new Error('blocked');
    },
  };
  assert.equal(readSmartLayersEnabled(broken), true);
  assert.doesNotThrow(() => writeSmartLayersEnabled(false, broken));
});
