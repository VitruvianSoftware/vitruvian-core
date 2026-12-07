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

// What each Context layer card (and the Space Missions list, as
// `space-missions`) shows right now, by its memory id: folded or open, its
// page and the rows on it. `rows` are the page's rows in the card's
// scope, `overhead` and `beyond` the page's rows under those dividers, and
// `filteredOut` the page's rows the layer's filter leaves out. The card writes
// this while it is on the page; the assistant's export reads it to say what
// the user sees.

const shown = new Map();

/**
 * @param {string} id The card's memory id.
 * @param {object} owner The card writing it.
 * @param {{folded: boolean, page: number, pages: number, rows: object[], overhead?: object[], beyond?: object[], filteredOut?: object[]}} view
 */
export function setCardShown(id, owner, view) {
  shown.set(id, { owner, view });
}

/** The card leaves the page; a newer card under the same id keeps its entry. */
export function clearCardShown(id, owner) {
  if (shown.get(id)?.owner === owner) shown.delete(id);
}

/** @returns {?{folded: boolean, page: number, pages: number, rows: object[], overhead?: object[], beyond?: object[], filteredOut?: object[]}} */
export function cardShown(id) {
  return shown.get(id)?.view ?? null;
}
