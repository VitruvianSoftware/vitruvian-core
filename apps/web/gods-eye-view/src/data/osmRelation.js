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
 * One kind of OpenStreetMap place near, or far from, another: where to search
 * for the other kind and how far the nearest one is. Straight lines between
 * the points OpenStreetMap gives (a centre, for an outline).
 *
 * @module data/osmRelation
 */
import { approxDistanceKm } from './approxDistance.js';
import { isSameOsmSite } from '../layers/osmPlaces/model.js';

const KM_PER_DEG = 111.32;
/** Slack over the flat-earth sum, so rounding never drops an edge place. */
const MARGIN = 1.01;

const wrapLon = (lon) => (lon > 180 ? lon - 360 : lon < -180 ? lon + 360 : lon);
/** Degrees going east from one longitude to another. */
const eastward = (from, to) => (((to - from) % 360) + 360) % 360;

/**
 * A [west, south, east, north] box grown by a distance on every side, across
 * the antimeridian where it reaches it (west > east).
 * @param {number[]} box
 * @param {number} km
 * @returns {number[]}
 */
export function growBox([west, south, east, north], km) {
  const dLat = (km / KM_PER_DEG) * MARGIN;
  const s = Math.max(-90, south - dLat);
  const n = Math.min(90, north + dLat);
  const cos = Math.cos((Math.max(Math.abs(s), Math.abs(n)) * Math.PI) / 180);
  const dLon = dLat / Math.max(cos, 1e-9);
  const width = west <= east ? east - west : eastward(west, east);
  return width + 2 * dLon >= 360
    ? [-180, s, 180, n]
    : [wrapLon(west - dLon), s, wrapLon(east + dLon), n];
}

/**
 * The nearest of `others` to a place, or null when there is none. The place
 * itself never counts; with `sameKind`, neither does its second mapping (a
 * node and an outline of one site).
 * @param {object} place Record from `mapOsmFeature`.
 * @param {object[]} others
 * @param {{sameKind?: boolean}} [options]
 * @returns {{km: number, place: object}|null}
 */
export function nearestPlace(place, others, { sameKind = false } = {}) {
  let best = null;
  for (const other of others) {
    if (other.id === place.id) continue;
    if (best && Math.abs(other.lat - place.lat) * KM_PER_DEG > best.km)
      continue;
    const km = approxDistanceKm(place.lat, place.lon, other.lat, other.lon);
    if (best && km >= best.km) continue;
    if (sameKind && isSameOsmSite(place, other)) continue;
    best = { km, place: other };
  }
  return best;
}

/**
 * How far around a place a box was searched, in km: nothing nearer than this
 * was missed.
 * @param {{lat: number, lon: number}} place
 * @param {number[]} box Searched box.
 */
export function searchedKm(place, [west, south, east, north]) {
  const toSide =
    Math.min(eastward(west, place.lon), eastward(place.lon, east)) *
    Math.cos((Math.max(Math.abs(south), Math.abs(north)) * Math.PI) / 180);
  const toPole = Math.min(place.lat - south, north - place.lat);
  return Math.min(toSide, toPole) * KM_PER_DEG;
}
