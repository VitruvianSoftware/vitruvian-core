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

import { formatNumber, t } from '../i18n/index.js';
import { distanceParts } from '../data/distanceFormat.js';

// iNaturalist privacy cells and Acartia observations rounded to 0.01°.
export const approximatePosition = (record) =>
  record?.obscured === true || record?.source === 'Acartia';

/**
 * A distance as a list row shows it: metres under a kilometre, one decimal
 * under ten kilometres, whole kilometres beyond.
 * @param {number} km
 * @param {boolean} [approximate] The position is a privacy cell or a rounded observation.
 * @returns {string}
 */
export function distanceText(km, approximate = false) {
  const parts = distanceParts(km * 1000);
  if (!parts) return '';
  const n = formatNumber(parts.value);
  const value = parts.unit === 'm' ? t('{n} m', { n }) : t('{n} km', { n });
  return approximate ? `${value} (${t('approximate')})` : value;
}
