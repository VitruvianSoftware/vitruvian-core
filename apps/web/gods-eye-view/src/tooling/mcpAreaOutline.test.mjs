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

// The local MCP server has the outlines its tools count a named place in:
// the boundary packs are read from disk, and the keyless geocoder says what
// kind of place a name is.
import test from 'node:test';
import assert from 'node:assert/strict';
import { createLocalToolServices } from '../../server/mcp/services.js';
import { resolveArea } from '../tools/area.js';

/** Services whose Photon knows one place. */
const servicesWith = (properties, coordinates) =>
  createLocalToolServices({
    photonUrl: 'https://photon.example.test/api/',
    fetchImpl: async (input) =>
      new URL(String(input)).pathname === '/api/geocode'
        ? Response.json({ code: 'NOMINATIM_DISABLED' }, { status: 503 })
        : Response.json({
            features: [
              {
                type: 'Feature',
                geometry: { type: 'Point', coordinates },
                properties,
              },
            ],
          }),
  });

test('MCP resolves a country to its bundled outline', async () => {
  const { places, outlines } = servicesWith(
    {
      name: 'Sweden',
      country: 'Sweden',
      type: 'country',
      osm_key: 'place',
      osm_value: 'country',
      extent: [10.59, 69.06, 24.18, 55.34],
    },
    [14.52, 59.67],
  );
  const place = await places.resolve('Sweden');
  assert.deepEqual(place.types, ['country']);
  const outline = await outlines.resolve('Sweden', place);
  assert.equal(outline.id, 'ne:country:sweden-sweden');
  assert.equal(outline.source, 'Natural Earth');
  assert.equal(outline.contains({ lat: 59.33, lon: 18.07 }), true);
  // Copenhagen is inside the geocoder's box, outside the outline.
  assert.equal(outline.contains({ lat: 55.62, lon: 12.65 }), false);
});

test('a country asked for and answered in another language has the same outline', async () => {
  const { places, outlines } = servicesWith(
    {
      name: 'Sverige',
      country: 'Sverige',
      countrycode: 'SE',
      type: 'country',
      osm_key: 'place',
      osm_value: 'country',
      extent: [10.59, 69.06, 24.18, 55.34],
    },
    [14.52, 59.67],
  );
  const area = await resolveArea(
    { place: 'Sverige' },
    { services: { places, outlines }, outline: true },
  );
  assert.equal(area.outline?.id, 'ne:country:sweden-sweden');
});

test('MCP gives a city that shares a name with its state no outline', async () => {
  const { places, outlines } = servicesWith(
    {
      name: 'New York',
      country: 'United States',
      state: 'New York',
      type: 'city',
      osm_key: 'place',
      osm_value: 'city',
      extent: [-74.26, 40.92, -73.7, 40.48],
    },
    [-74.01, 40.71],
  );
  const place = await places.resolve('New York');
  assert.deepEqual(place.types, ['locality']);
  assert.equal(await outlines.resolve('New York', place), null);
});
