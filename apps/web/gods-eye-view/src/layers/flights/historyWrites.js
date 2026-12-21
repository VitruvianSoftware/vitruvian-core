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

import {
  liftGroundedHistory,
  standHistoryAt,
} from '../../data/timelineHistory.js';

/**
 * The in-place edits the Flights and Military parts make to a contact's
 * position history, by the store and id the history is kept under, so a
 * caller that keeps a copy of the histories can repeat each edit. A part
 * takes these from its context (`historyWrites`), this module by default.
 */

/**
 * Lift a grounded contact's history onto the floor (`liftGroundedHistory`).
 * @param {Map<string, object[]>} store The layer's histories, by id.
 * @param {string} id
 * @param {{x: number, y: number, z: number}} position The newest fix lifted (ECEF).
 * @param {number|null} fromM The height it was drawn at.
 * @param {number} toM The height it is lifted to.
 */
export function lift(store, id, position, fromM, toM) {
  liftGroundedHistory(store.get(id), position, fromM, toM);
}

/**
 * Stand every fix of a contact's history at one height (`standHistoryAt`).
 * @param {Map<string, object[]>} store The layer's histories, by id.
 * @param {string} id
 * @param {number} heightM
 */
export function stand(store, id, heightM) {
  standHistoryAt(store.get(id), heightM);
}
