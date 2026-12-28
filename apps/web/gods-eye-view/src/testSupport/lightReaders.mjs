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

const KINDS = new Set(['7500', '7600', '7700']);

/**
 * That a layer's light readers agree with its analyst records: a point and
 * the same record for each with a position, in the same order, and every
 * record whose transponder reports an emergency or priority status.
 * @returns {{placed: Array<object>, warning: Array<object>}}
 */
export function assertLightReaders(layer) {
  const records = layer.getAnalystRecords(100_000);
  const placed = records.filter(
    ({ lat, lon }) => Number.isFinite(lat) && Number.isFinite(lon),
  );
  const { source, points } = layer.getNearbyRecords();
  const read = [];
  for (const point of points) {
    const { lat, lon } = point;
    read.push({ lat, lon, record: source.recordForPoint(point) });
  }
  assert.deepEqual(
    read,
    placed.map((record) => ({ lat: record.lat, lon: record.lon, record })),
  );
  const warning = records.filter(
    ({ emergency, emergencyKind, squawk }) =>
      emergency || emergencyKind || KINDS.has(squawk),
  );
  if (layer.getWarningRecords)
    assert.deepEqual(layer.getWarningRecords(), warning);
  return { placed, warning };
}
