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

import { VESSEL_KIND_STYLES } from './vesselTypes.js';

/**
 * The English name of each vessel category (`VESSEL_CATEGORIES` in
 * vesselTypes.js): the vessels row's chips and the Context split. Both show
 * it through t() with the context below, so a chip reads as a plural
 * category name in every language, apart from the card's ship type words
 * (ru «Грузовые», not «Грузовое»).
 */
export const VESSEL_CATEGORY_LABELS = Object.freeze({
  tankers: 'Tankers',
  cargo: 'Cargo',
  passenger: 'Passenger',
  fishing: 'Fishing',
  service: 'Service',
  leisure: 'Leisure',
  other: 'Other',
});

/** The t() context of the category names. */
export const VESSEL_CATEGORY_CONTEXT = 'vessel category';

/**
 * Each category's chip colour: a representative colour, the map colour of
 * the vessel kind most of its ships are (`VESSEL_KIND_STYLES`). It is not
 * every contact's colour: each keeps its own kind's (a high-speed craft is
 * Passenger in lime, a sailing vessel Leisure in purple, a military vessel
 * Service in grey, a station Other in the aids' white).
 */
export const VESSEL_CATEGORY_SWATCH = Object.freeze({
  tankers: VESSEL_KIND_STYLES.tanker.css,
  cargo: VESSEL_KIND_STYLES.cargo.css,
  passenger: VESSEL_KIND_STYLES.passenger.css,
  fishing: VESSEL_KIND_STYLES.fishing.css,
  service: VESSEL_KIND_STYLES.tug.css,
  leisure: VESSEL_KIND_STYLES.pleasure.css,
  other: VESSEL_KIND_STYLES.other.css,
});
