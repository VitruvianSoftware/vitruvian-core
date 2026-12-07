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

import { isOverheadAircraftLayer } from './inspectorOverhead.js';
import { overheadRangeKm } from './contextRadius.js';
import { SATELLITE_NEARBY_LAYERS } from './spotConditions.js';
import { supportsLocalScopes } from './stores/entityCard.js';

/** Whether a layer's Nearby comes from Inspect's local-scope reader. */
export const readsLocalScope = (id) =>
  supportsLocalScopes(id) || isOverheadAircraftLayer(id);

/** Nearby groups with the item's own layer first, the rest in their order. */
export const ownLayerFirst = (groups, ownLayer) => [
  ...groups.filter((group) => group.layerId === ownLayer),
  ...groups.filter((group) => group.layerId !== ownLayer),
];

/**
 * Whether a layer's short Nearby list fills from what it has seen: never
 * in a search, and on a satellite's card only for the layers it lists past
 * its swath.
 */
export const remembersSeen = (
  layerId,
  { query = '', satellite = false } = {},
) => !query && (!satellite || SATELLITE_NEARBY_LAYERS.includes(layerId));

/**
 * What a card's Nearby reads at a point: `scoped`, each local-scope layer
 * through Inspect's reader, and `lists`, the other layers through the Nearby
 * reader. A satellite card lists rows past its swath only up to a page; a
 * search reads no local scope.
 * `scope` (`{at, limit, beyond, cache}`) lets the scoped read differ from the
 * lists (the export reads its lists at the shared point).
 * With `listUnread` (the export), a local-scope layer whose scoped read gives
 * nothing or throws is listed by the Nearby reader instead; `scopedIds` then
 * names only the layers read.
 */
export function nearbyGroups(
  store,
  {
    lat,
    lon,
    live = [],
    radiusKm,
    ownLayer = '',
    excludeKey = '',
    query = '',
    satellite = false,
    scopedRead = true,
    anchorAltitudeM = 0,
    limit,
    beyond,
    page,
    cache = true,
    scope = {},
    listUnread = false,
  },
) {
  const {
    at: scopedAt = { lat, lon },
    limit: scopedLimit = limit,
    beyond: scopedBeyond = beyond,
    cache: scopedCache = cache,
  } = scope;
  const scopedRows =
    scopedRead && !query && !satellite
      ? live.filter((row) => readsLocalScope(row.id))
      : [];
  const read = (row) => {
    const group = store.inspectorGroup?.(row.id, radiusKm, {
      row,
      anchor: {
        lat: scopedAt.lat,
        lon: scopedAt.lon,
        altitudeM: anchorAltitudeM,
      },
      excludeKey: row.id === ownLayer ? excludeKey : '',
      limit: scopedLimit,
      beyond: scopedBeyond,
      overheadRadius: overheadRangeKm.value,
      ...(scopedCache === false && { cache: false }),
    });
    return group && { ...group, layerId: row.id, layerName: row.name };
  };
  const scoped = scopedRows
    .map((row) => {
      if (!listUnread) return read(row);
      try {
        return read(row);
      } catch {
        return null;
      }
    })
    .filter(Boolean);
  const scopedIds = listUnread
    ? scoped.map((group) => group.layerId)
    : scopedRows.map((row) => row.id);
  let found = store.nearbyLayers(lat, lon, {
    radiusKm,
    query,
    limit: query ? 12 : limit,
    beyond: query ? 0 : satellite ? page : beyond,
    beyondLayers: satellite ? SATELLITE_NEARBY_LAYERS : null,
    excludeKey,
    excludeLayers: ['radio', ...scopedIds],
    closestFlights: !(query || satellite),
    ...(cache === false && { cache: false }),
  });
  if (satellite && !query)
    found = found.map((list) => ({
      ...list,
      beyond: list.beyond?.slice(0, Math.max(0, page - (list.count ?? 0))),
    }));
  return { scoped, scopedIds, lists: found };
}
