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
 * Natural Earth country and sea names in the UI languages,
 * from `local_data/natural_earth/names/<locale>.json` (schema and sources:
 * that folder's README). `naturalEarthName` answers from loaded files only.
 *
 * @module data/naturalEarthNames
 */
import { LOCALES } from '../i18n/shippedLocales.js';
import { loadBundledJson } from './bundledJson.js';
import { createRetryableLoader } from './retryableLoad.js';

const NAMES = new Map();
const loaders = new Map();

/**
 * Load a locale's names, once.
 * @param {string} locale
 * @returns {Promise<boolean>} True once loaded, false for a locale without a
 * file (English). Rejects when the file fails to load.
 */
export function loadNaturalEarthNames(locale) {
  if (locale === 'en' || !LOCALES.includes(locale))
    return Promise.resolve(false);
  let load = loaders.get(locale);
  if (!load) {
    load = createRetryableLoader(async () => {
      const file = await loadBundledJson(
        // Vite emits every names file for this template URL.
        new URL(
          `./local_data/natural_earth/names/${locale}.json`,
          import.meta.url,
        ),
      );
      NAMES.set(locale, new Map(Object.entries(file?.names || {})));
      return true;
    });
    loaders.set(locale, load);
  }
  return load();
}

/**
 * A Natural Earth place's name in `locale`: "Östersjön" for "Baltic Sea" in
 * sv. Null when that locale's names are not loaded or do not differ.
 * @param {string} name English name, as the packs carry it.
 * @param {string} locale
 * @returns {?string}
 */
export function naturalEarthName(name, locale) {
  if (typeof name !== 'string') return null;
  return NAMES.get(locale)?.get(name.trim().toLowerCase()) ?? null;
}
