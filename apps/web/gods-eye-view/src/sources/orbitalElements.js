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

import { json2satrec, twoline2satrec } from 'satellite.js';
import { parseTleText, tleCatalogNumber, tleLineLaunchYear } from './tle.js';

/**
 * Parse a CelesTrak GP catalog into `{ name, omm }` or `{ name, line1, line2 }`
 * entries. OMM JSON carries the six-digit catalog numbers TLE cannot; TLE text
 * stays accepted for caches written before the switch. Records without a
 * catalog number or epoch are skipped without dropping the ones that follow.
 */
export function parseOrbitalElements(text) {
  const body = String(text).trim();
  if (!body.startsWith('[')) return parseTleText(body);
  let records;
  try {
    records = JSON.parse(body);
  } catch {
    return [];
  }
  if (!Array.isArray(records)) return [];
  return records.flatMap((omm) =>
    Number.isSafeInteger(omm?.NORAD_CAT_ID) && typeof omm.EPOCH === 'string'
      ? [{ name: String(omm.OBJECT_NAME ?? '').trim(), omm }]
      : [],
  );
}

/** The SGP4 record for a parsed entry; callers check `satrec.error`. */
export function satrecFromElements(entry) {
  return entry.omm
    ? json2satrec(entry.omm)
    : twoline2satrec(entry.line1, entry.line2);
}

/** The NORAD catalog number of a parsed entry, or null. */
export function elementsCatalogNumber(entry) {
  return entry.omm ? entry.omm.NORAD_CAT_ID : tleCatalogNumber(entry.line1);
}

/** The launch year from a parsed entry's international designator, or null. */
export function elementsLaunchYear(entry) {
  if (entry.omm) {
    const match = /^(\d{4})-/.exec(String(entry.omm.OBJECT_ID ?? ''));
    return match ? Number(match[1]) : null;
  }
  return tleLineLaunchYear(entry.line1);
}

/**
 * The COSPAR ID (`1998-067A`) of an OMM entry, or null. TLE line 1 only
 * carries a two-digit year; `cosparIdFromTleLine1` reads that form.
 */
export function elementsCosparId(entry) {
  const id = String(entry.omm?.OBJECT_ID ?? '').trim();
  return /^\d{4}-\d{3}[A-Z]{1,3}$/.test(id) ? id : null;
}
