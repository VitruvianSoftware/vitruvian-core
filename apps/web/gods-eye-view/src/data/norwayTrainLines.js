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
 * Norway (Entur), by line, with the counties (fylker, as of 2024) at each
 * end of the line, read from each codespace's GTFS `route_long_name`
 * (2026-11-06):
 *  - local: the `L` lines (L1, L2, L2x, L4 Bergen–Arna, L5 Jærbanen) and the
 *    Flytoget airport expresses (FLY1, FLY2).
 *  - international, to Sweden: F1 Oslo–Karlstad, RE20/RX20 Oslo–Göteborg,
 *    R71 Meråkerbanen (Trondheim–Storlien).
 *  - national, crossing a county line: the long-distance F4 Bergensbanen,
 *    F5 Sørlandsbanen, F6 Dovrebanen, F7 Nordlandsbanen; and the regional
 *    lines whose ends are in different counties (R12 Buskerud–Akershus, R13,
 *    R14, R21, R22, R23, R31, RE10, RE11/RX11, RE30, R40 Vestland–Buskerud,
 *    R60 Rørosbanen, R65 Raumabanen).
 *  - regional, inside one county: R55 (Telemark), R50 Sørtoget lokal
 *    (Agder), R70 Trønderbanen (Trøndelag), R75 Saltenpendelen (Nordland),
 *    and R45 Flåmsbana (Vestland, a tourist line).
 * Vy runs replacement buses under the train line ids; their journeys are
 * `ServiceJourney:BUS-*` and are not Rail's: Transit draws them.
 */
export const NORWAY_TRAIN_LINES = Object.freeze({
  local: Object.freeze([
    'VYG:Line:L1',
    'VYG:Line:L2',
    'VYG:Line:L2x',
    'VYG:Line:L4',
    'GOA:Line:59',
    'FLT:Line:FLY1',
    'FLT:Line:FLY2',
  ]),
  international: Object.freeze([
    'VYG:Line:F1',
    'VYG:Line:RE20',
    'VYG:Line:RX20',
    'SJN:Line:72',
  ]),
  national: Object.freeze([
    'VYG:Line:F4',
    'GOA:Line:50',
    'SJN:Line:21',
    'SJN:Line:71',
    'VYG:Line:R12',
    'VYG:Line:R13',
    'VYG:Line:R13x',
    'VYG:Line:R14',
    'VYG:Line:R21',
    'VYG:Line:R22',
    'VYG:Line:R23',
    'VYG:Line:R23x',
    'VYG:Line:R31',
    'VYG:Line:RE10',
    'VYG:Line:RE11',
    'VYG:Line:RX11',
    'VYG:Line:RE30',
    'VYG:Line:R40',
    'SJN:Line:25',
    'SJN:Line:22',
  ]),
  regional: Object.freeze([
    'VYG:Line:R55',
    'GOA:Line:53',
    'SJN:Line:26',
    'SJN:Line:79',
  ]),
  touristRegional: Object.freeze(['VYG:Line:R45']),
});
const LINE_IDS = new Set(Object.values(NORWAY_TRAIN_LINES).flat());

/**
 * Whether the Rail layer draws this Entur journey: a listed line, and not
 * one of the replacement buses Vy runs under train line ids
 * (`ServiceJourney:BUS-*`). Transit draws every other Entur journey.
 * @param {string|null} routeId
 * @param {string|null} [tripId]
 * @returns {boolean}
 */
export function railDrawsNorwayJourney(routeId, tripId = null) {
  if (/:ServiceJourney:BUS-/.test(String(tripId ?? ''))) return false;
  return LINE_IDS.has(String(routeId ?? ''));
}
