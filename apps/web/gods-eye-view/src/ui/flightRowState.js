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

import { airportCode, airportsWithin } from '../data/airports.js';
import { t } from '../i18n/index.js';
import {
  AIRPORT_GROUND_KM,
  AIRPORT_GUESS_KM,
  CLIMB_MPS,
  guessTraffic,
} from './placeCard.js';

/** Whether a flight could be at, leaving or coming into an airport. */
export function mightHaveAirportState(record) {
  return (
    record?.onGround === true ||
    (record?.onGround === false &&
      Number.isFinite(record.altitudeM) &&
      Number.isFinite(record.verticalRateMps) &&
      Math.abs(record.verticalRateMps) >= CLIMB_MPS)
  );
}

/**
 * A flight row's note, judged the way the airport card judges its routeless
 * traffic: "At {airport}" on the ground, "Departing" or "Arriving" near the
 * nearest airport, or '' when neither.
 */
export function flightRowState(record, airports) {
  if (!mightHaveAirportState(record)) return '';
  const ground = record.onGround === true;
  const airport = airportsWithin(
    airports,
    record.lat,
    record.lon,
    ground ? AIRPORT_GROUND_KM : AIRPORT_GUESS_KM,
  )[0];
  if (!airport) return '';
  if (ground) return t('At {airport}', { airport: airportCode(airport) });
  const guess = guessTraffic(
    { record, km: airport.distanceKm },
    airport,
    () => false,
  );
  if (guess === 'departing') return t('Departing', { context: 'flight' });
  if (guess === 'arriving') return t('Arriving', { context: 'flight' });
  return '';
}
