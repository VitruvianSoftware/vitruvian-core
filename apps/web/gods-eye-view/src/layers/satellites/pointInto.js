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
 * A satellite dot's position read into the caller's own vector, for code that
 * keeps it while it asks for other dots, steps the catalog or waits a frame.
 * A rendering may answer `_pointPosition` with one view it re-aims on every call,
 * so its object is never kept.
 */

/**
 * Copy the dot of `noradId` into `out` (x, y, z, in that order) through the
 * rendering facade's `_pointPositionInto(noradId, out)`. A facade without it
 * is read through `_pointPosition`, copied at once.
 * @param {object} rendering The satellites' rendering facade.
 * @param {number} noradId
 * @param {{x: number, y: number, z: number}} out Receives the position.
 * @returns {boolean} Whether the dot has a position; false leaves `out`
 *   untouched.
 */
export function pointInto(rendering, noradId, out) {
  if (typeof rendering._pointPositionInto === 'function')
    return rendering._pointPositionInto(noradId, out);
  const position = rendering._pointPosition(noradId);
  if (!position) return false;
  out.x = position.x;
  out.y = position.y;
  out.z = position.z;
  return true;
}
