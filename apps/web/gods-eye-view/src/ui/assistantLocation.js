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
  ACARTIA_PRECISION_DEG,
  OBSCURED_CELL_DEG,
} from '../layers/wildlifeSightings/records.js';

/** The position a card can share with the assistant, at its public precision. */
export function assistantLocation(card) {
  if (!Number.isFinite(card?.lat) || !Number.isFinite(card?.lon)) return null;
  const rounded = card.source === 'Acartia';
  const digits = rounded ? 2 : 3;
  const coordinates = {
    lat: Number(card.lat.toFixed(digits)),
    lon: Number(card.lon.toFixed(digits)),
    ...(rounded && { roundedToDegrees: ACARTIA_PRECISION_DEG }),
  };
  return card.obscured
    ? {
        approximateCellCenter: {
          ...coordinates,
          cellSizeDegrees: OBSCURED_CELL_DEG,
        },
      }
    : coordinates;
}
