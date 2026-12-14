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

/**
 * @module render/cesium/memoryClass
 * @description Whether the device the app runs on is short of memory, for
 * the budgets that shrink on one.
 */

/**
 * Whether a device is short of memory: a phone or tablet (touch only), or
 * one reporting 4 GB of memory or less.
 * @param {{touchOnly?: boolean, deviceMemory?: number}} [device]
 * @returns {boolean}
 */
export function isConstrainedMemoryClass({ touchOnly, deviceMemory } = {}) {
  return (
    Boolean(touchOnly) || (Number.isFinite(deviceMemory) && deviceMemory <= 4)
  );
}

/**
 * What `isConstrainedMemoryClass` reads of this browser: touch only as the
 * quality port's probe takes it, and the memory the browser reports.
 * @returns {{touchOnly: boolean, deviceMemory?: number}}
 */
export function browserMemoryClass() {
  const media = (query) => globalThis.matchMedia?.(query).matches === true;
  return {
    touchOnly: media('(pointer: coarse)') && !media('(any-pointer: fine)'),
    deviceMemory: globalThis.navigator?.deviceMemory,
  };
}
