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

import { getLocale } from '../i18n/index.js';

const text = (value) => String(value ?? '').trim();

const ACRONYMS = new Set([
  'AIS',
  'EPIRB',
  'HSC',
  'LNG',
  'LPG',
  'MOB',
  'RACON',
  'SAR',
  'SART',
  'VTS',
]);

/** The text with its first letter upper-cased by the rules of the app's language. */
export const upperFirst = (text) => {
  const locale = getLocale();
  return text.charAt(0).toLocaleUpperCase(locale) + text.slice(1);
};

/** An all-capitals label in sentence case in the app's language ("HIGH-SPEED" → "High-speed"); known acronyms stay capitals. */
export function sentenceCase(label) {
  const locale = getLocale();
  const shown = text(label);
  if (!/\p{Lu}/u.test(shown) || shown !== shown.toLocaleUpperCase(locale))
    return shown;
  const lower = shown.toLocaleLowerCase(locale);
  const cased = upperFirst(lower);
  return cased.replace(/\p{L}+/gu, (word) =>
    ACRONYMS.has(word.toUpperCase()) ? word.toUpperCase() : word,
  );
}
