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

import { watch } from 'vue';
import { drawnPlaceIdentity } from './placeCard.js';
import { DRAW_MARK_DETAILS_EVENT } from './contextEvents.js';

/**
 * Drawn shapes in Context. A click on a shape (Draw's details event), and a
 * shape just finished, open the shape's page in Context ▸ Areas. A shape
 * renamed or reshaped while its card on Inspect shows is read again, and a
 * removed one closes it. Call from a component's
 * setup; returns the stop.
 * @param {{display: object, cards: object, pinned: object, areas: object,
 *   doc?: Document}} deps The display, entity card, pinned and areas stores.
 * @returns {() => void}
 */
export function useDrawnShapeCards({
  display,
  cards,
  areas,
  doc = globalThis.document,
}) {
  const rows = () => display.draw?.marks ?? [];
  const rowOf = (id) => rows().find((row) => row.id === id);
  const open = (row) => areas.openArea(`drawn:${row.id}`);
  const onDetails = (event) => {
    const row = rowOf(event?.detail?.id);
    if (row) open(row);
  };
  doc?.addEventListener?.(DRAW_MARK_DETAILS_EVENT, onDetails);
  // A shape just finished opens its card, unless it was drawn for another
  // feature that asked for none (the draw tool's `drawOnce`).
  const stopFinished = watch(
    () => display.draw?.finished?.seq,
    (seq, before) => {
      const finished = display.draw?.finished;
      if (seq === before || !finished?.openCard) return;
      const row = rowOf(finished.id);
      if (row?.summary) open(row);
    },
  );
  const stopSync = watch(rows, (list) => {
    const shown = cards.card?.identity;
    if (typeof shown?.id !== 'string' || !shown.id.startsWith('drawn:')) return;
    const row = list.find((entry) => `drawn:${entry.id}` === shown.id);
    if (!row?.summary) {
      cards.clear();
      return;
    }
    const drawn = shown.place?.drawn;
    const changed =
      shown.label !== row.title ||
      drawn?.points !== row.summary.points ||
      drawn?.areaM2 !== row.summary.areaM2 ||
      drawn?.lengthM !== row.summary.lengthM;
    if (changed) cards.reread(drawnPlaceIdentity(row));
  });
  return () => {
    doc?.removeEventListener?.(DRAW_MARK_DETAILS_EVENT, onDetails);
    stopFinished();
    stopSync();
  };
}
