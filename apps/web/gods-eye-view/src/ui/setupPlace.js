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
 * A Setup place field's suggestions as you type: the same keyless place
 * search the search box uses (Photon; PHOTON_URL set empty turns it off).
 * Provided under PLACE_SUGGESTER, so a test can give its own.
 */
import { createPlaceSuggester } from '../search/placeSuggestions.js';
import { PHOTON_SETTING } from '../search/photonSetting.js';

export const PLACE_SUGGESTER = Symbol('gev-place-suggester');

let shared = null;
/** The app's suggester, made once. */
export function defaultPlaceSuggester() {
  shared ??= createPlaceSuggester(
    PHOTON_SETTING === undefined ? {} : { endpoint: PHOTON_SETTING || null },
  );
  return shared;
}

/** A suggestion as a place field's value. */
export function placeOfSuggestion(found) {
  return { label: found.name, lat: found.latitude, lon: found.longitude };
}
