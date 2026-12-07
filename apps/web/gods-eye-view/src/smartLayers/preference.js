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

export const SMART_LAYERS_STORAGE_KEY = 'gev:smart-layers:v1';

function defaultStorage() {
  try {
    return globalThis.localStorage ?? null;
  } catch {
    return null;
  }
}

/**
 * Read the persisted Smart Layers switch. Absent, unknown or unreadable values
 * default to enabled (`true`); only `'0'` turns it off.
 *
 * @param {Pick<Storage, 'getItem'>|null} [storage]
 * @returns {boolean}
 */
export function readSmartLayersEnabled(storage = defaultStorage()) {
  if (!storage || typeof storage.getItem !== 'function') return true;
  try {
    return storage.getItem(SMART_LAYERS_STORAGE_KEY) !== '0';
  } catch {
    return true;
  }
}

/**
 * Persist the Smart Layers switch (`'1'` or `'0'`). Storage failures are
 * swallowed so private browsing and locked storage never break the toggle.
 *
 * @param {boolean} enabled
 * @param {Pick<Storage, 'setItem'>|null} [storage]
 */
export function writeSmartLayersEnabled(enabled, storage = defaultStorage()) {
  if (!storage || typeof storage.setItem !== 'function') return;
  try {
    storage.setItem(SMART_LAYERS_STORAGE_KEY, enabled ? '1' : '0');
  } catch {
    // storage unavailable
  }
}
