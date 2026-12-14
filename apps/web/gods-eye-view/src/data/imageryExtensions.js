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
 * What an app has added to Recent Imagery (src/layers/recentImagery/
 * extensions.js): products, satellites, display presets, the kinds they
 * belong to and the kinds' labels. Link decoding and the layer read it here,
 * so an app registers once at start-up, before any link or saved state is
 * read. Nothing is registered in Core itself.
 */

const EMPTY = Object.freeze({
  products: Object.freeze({}),
  satellites: Object.freeze({}),
  displays: Object.freeze([]),
  kinds: Object.freeze([]),
  kindLabels: Object.freeze({}),
});

let current = EMPTY;

/**
 * @returns {{
 *   products: Readonly<Record<string, object>>,
 *   satellites: Readonly<Record<string, {name: string, norad: number, family: string, code: string}>>,
 *   displays: ReadonlyArray<object>,
 *   kinds: ReadonlyArray<string>,
 *   kindLabels: Readonly<Record<string, string>>,
 * }} The registered extensions; empty when none.
 */
export function imageryExtensions() {
  return current;
}

/** Whether anything was registered. */
export function hasImageryExtensions() {
  return current !== EMPTY;
}

/**
 * Stores a validated registration (extensions.js validates it).
 * @param {object} value
 */
export function setImageryExtensions(value) {
  current = Object.freeze({
    products: Object.freeze({ ...value.products }),
    satellites: Object.freeze({ ...value.satellites }),
    displays: Object.freeze([...value.displays]),
    kinds: Object.freeze([...value.kinds]),
    kindLabels: Object.freeze({ ...value.kindLabels }),
  });
}

/** Back to nothing registered; for tests. */
export function resetImageryExtensionsForTests() {
  current = EMPTY;
}
