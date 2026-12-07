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

import { COUNTRY_CENTRES, ZONE_COUNTRIES } from './data/homeCountries.js';
import { START_VIEW } from './camera.js';

/**
 * The visitor's country, guessed from the browser's time zone and, for a zone
 * that belongs to no country (UTC), the region of a preferred language
 * ("en-GB"). Nothing leaves the browser. Null when neither names one.
 * @param {{timeZone?: string|null, languages?: readonly string[]}} [where]
 * @returns {string|null} ISO 3166 code, e.g. 'DE'
 */
export function homeCountry({
  timeZone = currentTimeZone(),
  languages = globalThis.navigator?.languages ?? [],
} = {}) {
  const byZone = ZONE_COUNTRIES[timeZone];
  if (byZone) return byZone;
  for (const language of languages) {
    const region = regionOf(language);
    if (region && COUNTRY_CENTRES[region]) return region;
  }
  return null;
}

/**
 * Look straight down over the visitor's country from the start height.
 * Use the default start view when the country is unknown.
 * @param {{timeZone?: string|null, languages?: readonly string[]}} [where]
 */
export function homeCountryView(where = {}) {
  const centre = COUNTRY_CENTRES[homeCountry(where)];
  if (!centre) return START_VIEW;
  const [lat, lon] = centre;
  return Object.freeze({ lon, lat, height: START_VIEW.height });
}

function currentTimeZone() {
  try {
    return new Intl.DateTimeFormat().resolvedOptions().timeZone ?? null;
  } catch {
    return null;
  }
}

function regionOf(language) {
  try {
    return new Intl.Locale(language).region ?? null;
  } catch {
    return null;
  }
}
