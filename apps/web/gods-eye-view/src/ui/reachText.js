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
 * The words for a flight-time area (src/data/reachArea.js), for its label on
 * the map, its page in Context ▸ Areas and the answer card.
 */
import { formatNumber, msg, t } from '../i18n/index.js';
import { formatDistanceText } from '../data/distanceFormat.js';
import {
  REACH_DEFAULT,
  REACH_SPEEDS_KMH,
  reachRadiusKm,
} from '../data/reachArea.js';
import { durationText } from './contextTime.js';

const AIRCRAFT = Object.freeze({
  jetliner: msg('Jetliner'),
  helicopter: msg('Helicopter'),
  light_aircraft: msg('Light aircraft'),
});

/** What the estimate leaves out. */
export const REACH_NOTE = msg(
  'Estimate: no wind, climb, fuel or closed airspace',
);

/** The aircraft a reach can be switched between, in order. */
export const REACH_AIRCRAFT = Object.freeze(Object.keys(AIRCRAFT));

export const reachAircraftText = (by) => t(AIRCRAFT[by]);

/** "1 h", "1 h 30 min" or "45 min", with "there and back" when it is both ways. */
export function reachTimeText({ minutes, roundTrip }) {
  const total = Math.round(minutes);
  const time =
    total >= 60 && total % 60 === 0
      ? t('{n} h', { n: formatNumber(total / 60) })
      : durationText(minutes);
  return roundTrip ? t('{time} there and back', { time }) : time;
}

/** Its name: "Arusha · 1 h · Jetliner". */
export const reachTitle = (reach) =>
  [reach.place, reachTimeText(reach), reachAircraftText(reach.by)]
    .filter(Boolean)
    .join(' · ');

/** A reach as an area's page shows it. */
export const reachView = (reach) => ({
  place: reach.place,
  title: reachTitle(reach),
  by: reach.by,
  assumed: reach.assumed,
  // One picked on the switch is no longer a guess, and can still be switched.
  guessed: reach.assumed && reach.by === REACH_DEFAULT,
  time: reachTimeText(reach),
  aircraft: reachAircraftText(reach.by),
  speed: t('{n} km/h', { n: formatNumber(REACH_SPEEDS_KMH[reach.by]) }),
  radius: formatDistanceText(reachRadiusKm(reach) * 1000),
});
