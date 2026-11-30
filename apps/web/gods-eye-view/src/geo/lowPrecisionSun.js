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

// USNO low-precision solar coordinates: about 1′ within two centuries of 2000.
import { norm360, RADIANS_PER_DEGREE } from './vector.js';

/**
 * The Sun's apparent ecliptic longitude, the obliquity of the ecliptic and the
 * Sun's declination at a UTC epoch time in milliseconds, all in radians.
 * @param {number} dateMs
 * @returns {{ eclipticLongitudeRad: number, obliquityRad: number, declinationRad: number }}
 */
export function lowPrecisionSun(dateMs) {
  const D = dateMs / 86400000 + 2440587.5 - 2451545.0; // days since J2000.0
  const g = norm360(357.529 + 0.98560028 * D) * RADIANS_PER_DEGREE;
  const q = norm360(280.459 + 0.98564736 * D);
  const eclipticLongitudeRad =
    norm360(q + 1.915 * Math.sin(g) + 0.02 * Math.sin(2 * g)) *
    RADIANS_PER_DEGREE;
  const obliquityRad = (23.439 - 0.00000036 * D) * RADIANS_PER_DEGREE;
  return {
    eclipticLongitudeRad,
    obliquityRad,
    declinationRad: Math.asin(
      Math.sin(obliquityRad) * Math.sin(eclipticLongitudeRad),
    ),
  };
}
