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
 * Place names as the page shows them.
 * No DOM.
 * @module ui/placeNames
 */
import {
  loadNaturalEarthNames,
  naturalEarthName,
} from '../data/naturalEarthNames.js';
import { getLocale, msg, t } from '../i18n/index.js';

/** The names areaActions gives a drawing or an outline that has none. */
export const UNNAMED_DRAWN_AREA = 'the drawn area';
export const UNNAMED_OUTLINED_AREA = 'the outlined area';

// The preset cities (CITY_POIS names, kept in step by placeNames.test.mjs),
// and Los Angeles, which voice results name for the analyst's region scopes.
const PLACE_NAME_KEYS = new Map(
  [
    msg('Austin'),
    msg('San Francisco'),
    msg('New York'),
    msg('Tokyo'),
    msg('London'),
    msg('Paris'),
    msg('Dubai'),
    msg('Washington DC'),
    msg('Tallinn'),
    msg('Los Angeles'),
  ].map((key) => [key, key]),
);

/**
 * A preset city name in the active language. Other text stays unchanged.
 * @param {string} name English place name, e.g. `Tokyo`.
 * @returns {string}
 */
export function localizePlaceName(name) {
  if (typeof name !== 'string') return name;
  const key = PLACE_NAME_KEYS.get(name.trim());
  return key ? t(key) : name;
}

/** Area levels (areaStore AREA_LEVELS) whose names Natural Earth translates. */
const NATURAL_EARTH_LEVELS = new Set(['country', 'natural']);

/**
 * Translate a Natural Earth country or sea when `level` is country or natural.
 * A natural region keeps its English name unless a country or sea has the
 * same name. A drawing keeps the name the person gave it. Other names follow
 * localizePlaceName.
 * @param {string} name English area name, e.g. `Baltic Sea`.
 * @param {?string} level The area's level: 'country', 'natural', 'admin1', 'drawn', …
 * @returns {string}
 */
export function localizeAreaName(name, level) {
  if (level === 'drawn') return name;
  if (NATURAL_EARTH_LEVELS.has(level)) {
    const local = naturalEarthName(name, getLocale());
    if (local) return local;
  }
  return localizePlaceName(name);
}

/**
 * Load the active language's Natural Earth names, so localizeAreaName can
 * name countries and seas in it. English loads nothing.
 * @returns {Promise<boolean>} Whether they are loaded.
 */
export function preloadPlaceNames() {
  return loadNaturalEarthNames(getLocale()).catch(() => false);
}

/** The preset city names this module translates (for tests). */
export const KNOWN_PLACE_NAMES = Object.freeze([...PLACE_NAME_KEYS.keys()]);
