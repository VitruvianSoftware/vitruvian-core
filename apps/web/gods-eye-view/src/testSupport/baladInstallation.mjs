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

import { normalizeMilitaryInstallations } from '../data/militaryInstallationData.js';

/** Balad Air Base as OpenStreetMap maps it: an Arabic name, with English and Russian names beside it. */
export const BALAD_TAGS = Object.freeze({
  military: 'airfield',
  name: 'قاعدة بلد الجوية',
  'name:en': 'Balad Air Base',
  'name:ru': 'Авиабаза Балад',
});

/** The site as the layer keeps it, normalized from its Overpass element. */
export function baladSite({ lat = 33.94, lon = 44.36 } = {}) {
  return normalizeMilitaryInstallations({
    elements: [
      { type: 'way', id: 1, center: { lat, lon }, tags: { ...BALAD_TAGS } },
    ],
  }).records[0];
}
