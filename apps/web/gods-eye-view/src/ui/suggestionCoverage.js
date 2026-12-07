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

const BASE32 = '0123456789bcdefghjkmnpqrstuvwxyz';

/** The four-character geohash shared by the offline coverage builder and UI. */
export function coverageCell({ lat, lon } = {}) {
  if (
    !Number.isFinite(lat) ||
    !Number.isFinite(lon) ||
    Math.abs(lat) > 90 ||
    Math.abs(lon) > 180
  )
    return '';
  let south = -90;
  let north = 90;
  let west = -180;
  let east = 180;
  let cell = '';
  let digit = 0;
  for (let bit = 0; bit < 20; bit++) {
    digit <<= 1;
    if (bit % 2 === 0) {
      const middle = (west + east) / 2;
      if (lon >= middle) {
        digit++;
        west = middle;
      } else east = middle;
    } else {
      const middle = (south + north) / 2;
      if (lat >= middle) {
        digit++;
        south = middle;
      } else north = middle;
    }
    if (bit % 5 === 4) {
      cell += BASE32[digit];
      digit = 0;
    }
  }
  return cell;
}
