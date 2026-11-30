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

/** With no local coverage information, only the globe has default suggestions. */
const GLOBE_DEFAULTS = ['satellites', 'flights', 'ais-live-vessels'];

/** With a layer on, what goes with it. */
const COMPANIONS = Object.freeze({
  flights: ['ais-live-vessels', 'satellites'],
  'ais-live-vessels': ['flights'],
  satellites: ['flights'],
  'local-firms': ['wind'],
  earthquakes: ['local-firms'],
});

const MAX_SUGGESTIONS = 3;

/**
 * Up to `MAX_SUGGESTIONS` layer ids to suggest.
 * @param {object[]} rows The data manager's layer rows.
 * @param {{globe?: boolean}} [view] Whether the view shows the whole globe.
 * @returns {string[]}
 */
export function suggestLayers(rows, { globe = false } = {}) {
  const byId = new Map((rows || []).map((row) => [row.id, row]));
  const on = (rows || []).filter((row) => row.enabled).map((row) => row.id);
  const candidates = [
    ...on.flatMap((id) => COMPANIONS[id] || []),
    ...(globe ? GLOBE_DEFAULTS : []),
  ];
  const picked = [];
  for (const id of candidates) {
    if (picked.length >= MAX_SUGGESTIONS) break;
    const row = byId.get(id);
    if (
      !row ||
      row.enabled ||
      picked.includes(id) ||
      row.showInTogglePanel === false ||
      row.stats?.keyRequired === true ||
      row.stats?.sourceUnavailable === true ||
      // AIS and FIRMS use server-side keys. Before a successful update the
      // browser cannot distinguish a keyless host from an unused feed.
      ((id === 'ais-live-vessels' || id === 'local-firms') &&
        !row.stats?.lastUpdate)
    )
      continue;
    picked.push(id);
  }
  return picked;
}
