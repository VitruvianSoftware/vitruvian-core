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
 * Low navigation accuracy reported by ADS-B aircraft, binned into H3 cells.
 *
 * Re-exports the pure GNSS model (`./model.js`) and binds the H3 cell
 * helpers directly to `h3-js`. Callers that want to defer loading `h3-js`
 * import `./model.js` and pass a loaded H3 module to `createGnssH3Records`.
 */
import { cellToBoundary, cellToLatLng, latLngToCell } from 'h3-js';
import { createGnssH3Records } from './model.js';

export * from './model.js';

export const { gnssCellKey, accumulateGnssObservations, binGnssCells } =
  createGnssH3Records({
    cellToBoundary,
    cellToLatLng,
    latLngToCell,
  });
