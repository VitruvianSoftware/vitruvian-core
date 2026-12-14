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
 * The app's display presets for the run's SHOW row (registered through
 * extensions.js). Core registers none, so the row and its notes stay hidden
 * until an app adds some.
 */
import { imageryExtensions } from '../../data/imageryExtensions.js';

/**
 * @param {string} kind
 * @returns {ReadonlyArray<object>} The kind's presets, in registration order.
 */
export function displaysFor(kind) {
  return imageryExtensions().displays.filter((display) =>
    display.kinds.includes(kind),
  );
}

/**
 * @param {string} id
 * @returns {object | null}
 */
export function displayFor(id) {
  return (
    imageryExtensions().displays.find((display) => display.id === id) ?? null
  );
}

/**
 * Whether a day of `productKey` can be drawn with `display`.
 * @param {object | null} display
 * @param {string} productKey
 * @returns {boolean}
 */
export function canShow(display, productKey) {
  return Boolean(display?.products.includes(productKey));
}

/**
 * The kind's view before a person picks one: the preset marked default,
 * else the first plain tile, else the first.
 * @param {string} kind
 * @returns {object | null}
 */
export function defaultDisplay(kind) {
  const displays = displaysFor(kind);
  return (
    displays.find((display) => display.default) ??
    displays.find((display) => display.recipe.type === 'tile') ??
    displays[0] ??
    null
  );
}
