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
 * @module entityMark
 * @description What Context marks an item with: the sprite the map draws it
 * with, for the layers that draw one per kind (aircraft by class, airport
 * vehicles and ground stations, vessels by type and the buoy of an aid to
 * navigation), or else its layer's glyph (`entityKind` in entityContext.js).
 */

import { isAircraftLayer } from '../data/aircraftLayerIds.js';
import {
  AIRCRAFT_CLASS_LABELS,
  classifyAircraft,
} from '../data/aircraftClass.js';
import { aircraftIcon } from '../data/aircraftIcons.js';
import {
  nonVesselAircraftGlyph,
  nonVesselSprite,
  vesselSprite,
} from '../data/vesselSprites.js';
import { nonVesselKind, vesselKind } from '../data/vesselTypes.js';

const VESSEL_LAYERS = new Set(['ais-live-vessels']);
const AIRCRAFT_KINDS = new Set(Object.keys(AIRCRAFT_CLASS_LABELS));
/** The kind an aid to navigation is marked as: the map's buoy. */
export const AID_MARK = 'aid';
/**
 * What a vessel layer's record that is not a vessel is marked as, by its
 * kind (`nonVesselKind`): the map's buoy, station mast, platform, aircraft
 * or helicopter.
 */
const NON_VESSEL_MARKS = new Set([
  AID_MARK,
  'station',
  'platform',
  'aircraft',
  'helicopter',
  'beacon',
]);

const text = (value) =>
  value === null || value === undefined ? '' : String(value).trim();

/**
 * The sprite kind of an item, read from its card (`aircraftClass`,
 * `modelSubject`) or its layer record, as the map picks it: an aircraft's
 * class (its own `aircraftClass`, else worked out from its type), a vessel's
 * kind, or what it is when it is not a vessel ({@link AID_MARK}, `station`,
 * `platform`, `aircraft` or `beacon`). Empty for a layer that draws no sprite
 * per kind.
 */
export function markKind(layerId, source) {
  if (!source) return '';
  const subject = source.modelSubject || source;
  if (isAircraftLayer(layerId)) {
    const own = text(source.aircraftClass);
    if (AIRCRAFT_KINDS.has(own)) return own;
    return classifyAircraft({
      typeCode: text(subject.typeCode ?? subject.type),
      category: subject.category ?? null,
    });
  }
  if (VESSEL_LAYERS.has(layerId)) {
    const type = subject.shipType ?? subject.type;
    const mark = nonVesselKind({
      type,
      typeBroad: subject.typeBroad,
      mmsi: subject.mmsi,
      destination: subject.destination,
      virtual: subject.virtual,
      sarAircraft: subject.sarAircraft,
      altitudeM: subject.altitudeM,
    });
    if (mark === 'aircraft') {
      return nonVesselAircraftGlyph(subject) === 'helicopter'
        ? 'helicopter'
        : 'aircraft';
    }
    return mark ?? vesselKind(type);
  }
  return '';
}

/**
 * The map sprite as an SVG data URI. Unknown kinds use the map's airliner
 * or default hull. Layers without sprites return an empty string.
 */
export function markSprite(layerId, kind = '') {
  if (isAircraftLayer(layerId))
    return aircraftIcon(AIRCRAFT_KINDS.has(kind) ? kind : 'airliner');
  if (!VESSEL_LAYERS.has(layerId)) return '';
  return NON_VESSEL_MARKS.has(kind)
    ? nonVesselSprite(kind)
    : vesselSprite(kind);
}
