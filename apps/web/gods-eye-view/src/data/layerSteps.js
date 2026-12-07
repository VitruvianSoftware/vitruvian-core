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
 * Cycle through an ordered list. With no selection, start at the first item
 * going forward or the last going back, unless the layer specifies a start.
 */
export function cycleIndex(currentIdx, step, count, missingIndex) {
  const total = Number.isFinite(count) ? Math.floor(count) : 0;
  if (total <= 0) return -1;
  const delta = Number.isFinite(step) ? Math.trunc(step) : 1;
  if (!Number.isFinite(currentIdx) || currentIdx < 0) {
    return missingIndex ?? (delta < 0 ? total - 1 : 0);
  }
  return (((Math.floor(currentIdx) + delta) % total) + total) % total;
}

/** Previous and Next actions for a Data Layers row, with localized labels. */
export function stepChips(noun, previousLabel, nextLabel, step, title) {
  const chip = (direction, label) => ({
    id: `${direction < 0 ? 'previous' : 'next'}-${noun}`,
    label,
    ...(title && { title }),
    icon: direction < 0 ? 'chevron_left' : 'chevron_right',
    action: true,
    onClick: () => step(direction),
  });
  return [chip(-1, previousLabel), chip(1, nextLabel)];
}
