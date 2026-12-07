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

import test from 'node:test';
import assert from 'node:assert/strict';
import { normalizeMilitaryInstallations } from '../data/militaryInstallationData.js';
import { setLocale } from '../i18n/index.js';
import { placeForSearch } from './placePick.js';

const [site] = normalizeMilitaryInstallations({
  elements: [
    {
      type: 'way',
      id: 1,
      center: { lat: 33.94, lon: 44.36 },
      tags: {
        military: 'airfield',
        name: 'قاعدة بلد الجوية',
        'name:en': 'Balad Air Base',
      },
    },
  ],
}).records;

const dataManager = {
  isEnabled: () => true,
  layers: new Map([
    ['military-installations', { module: { getRecordsNear: () => [site] } }],
  ]),
};

test("a search for a site's mapped or English name opens the loaded site", async (t) => {
  t.after(() => setLocale('en'));
  for (const locale of ['ar', 'ru']) {
    setLocale(locale);
    const found = await placeForSearch(
      {
        query: 'قاعدة بلد الجوية',
        label: 'قاعدة بلد الجوية',
        lat: 33.945,
        lon: 44.362,
      },
      { dataManager, findAirport: async () => null, airportWaitMs: 1 },
    );
    const english = await placeForSearch(
      {
        query: 'Balad Air Base',
        label: 'Balad Air Base',
        lat: 33.945,
        lon: 44.362,
      },
      { dataManager, findAirport: async () => null, airportWaitMs: 1 },
    );
    assert.equal(found.identity.layerId, 'military-installations');
    assert.equal(english.identity.layerId, 'military-installations');
  }
});
