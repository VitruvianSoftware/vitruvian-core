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

import { foldPlaceText } from '../data/placeNames.js';

/** OSM keys of businesses and single buildings, which borrow places' names. */
const BUSINESS_OSM_KEYS = Object.freeze(
  new Set([
    'amenity',
    'building',
    'club',
    'craft',
    'healthcare',
    'office',
    'shop',
  ]),
);

/** Whether an OSM key is a business's or a building's. */
export const isBusinessKey = (key) => BUSINESS_OSM_KEYS.has(key);

/**
 * Whether `query`, typed without a comma, names a place and then where it is:
 * it starts with `name`, and every word after that is in `where`, the address.
 * "Soho London" is Soho in London, as "Soho, London" is.
 */
export function namesPlaceWithin(query, name, where) {
  if (String(query ?? '').includes(',')) return false;
  const whole = foldPlaceText(query);
  const head = foldPlaceText(name);
  if (!head || !whole.startsWith(`${head} `)) return false;
  const address = ` ${foldPlaceText(where)} `;
  return whole
    .slice(head.length + 1)
    .split(' ')
    .every((word) => address.includes(` ${word} `));
}
