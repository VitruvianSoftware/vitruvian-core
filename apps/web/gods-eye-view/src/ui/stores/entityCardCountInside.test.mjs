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

import assert from 'node:assert/strict';
import test from 'node:test';
import { createPinia } from 'pinia';
import { useEntityCardStore } from './entityCard.js';

const SQUARE = {
  type: 'Polygon',
  coordinates: [
    [
      [4, 51],
      [4.1, 51],
      [4.1, 51.1],
      [4, 51.1],
      [4, 51],
    ],
  ],
};

/** A store over layers given as `{id, name, records, stats, module?}`, all on. */
function setup(layers) {
  const rows = layers.map((layer) => ({
    enabled: true,
    ...layer,
    module: {
      name: layer.name,
      getAnalystRecords: () => layer.records,
      ...(layer.module || {}),
    },
  }));
  const dataManager = {
    layers: new Map(rows.map((row) => [row.id, row])),
    isEnabled: (id) => rows.some((row) => row.id === id && row.enabled),
    getAll: () => rows,
    subscribe: () => () => {},
  };
  const store = useEntityCardStore(createPinia());
  store.connect({ dataManager: () => dataManager });
  return store;
}

test('countInside names the layers still loading or unavailable instead of counting them as empty', () => {
  const now = Date.now();
  const inside = { id: 'v1', lat: 51.05, lon: 4.05 };
  const store = setup([
    {
      id: 'vessels',
      name: 'Vessels',
      records: [inside],
      stats: { count: 1, lastUpdate: now },
    },
    {
      id: 'quiet',
      name: 'Quiet',
      records: [],
      stats: { count: 0, lastUpdate: now },
    },
    {
      id: 'local-feed',
      name: 'Local feed',
      records: [],
      stats: { count: 0, loading: true },
    },
    {
      id: 'quakes',
      name: 'Earthquakes',
      records: [],
      stats: { count: 0, status: 503 },
    },
    // A layer that keeps no records (a raster) is neither counted nor waited for.
    {
      id: 'imagery',
      name: 'Imagery',
      records: [],
      stats: { count: 0 },
      module: { getAnalystRecords: undefined },
    },
  ]);
  const counted = store.countInside(SQUARE);
  assert.equal(counted.on, 5);
  assert.deepEqual(counted.rows, [
    { layerId: 'vessels', name: 'Vessels', count: 1 },
  ]);
  assert.deepEqual(counted.waiting, [
    { layerId: 'local-feed', name: 'Local feed', state: 'loading' },
    { layerId: 'quakes', name: 'Earthquakes', state: 'unavailable' },
  ]);
});
