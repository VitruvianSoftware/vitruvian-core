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

// The local MCP server's place lookup without a server geocoder.
import test from 'node:test';
import assert from 'node:assert/strict';
import { createLocalToolServices } from '../../server/mcp/services.js';

function services(photonUrl) {
  const asked = [];
  const { places } = createLocalToolServices({
    photonUrl,
    fetchImpl: async (input) => {
      const url = new URL(String(input));
      asked.push(url.host);
      if (url.pathname === '/api/geocode')
        return Response.json({ code: 'NOMINATIM_DISABLED' }, { status: 503 });
      return Response.json({
        features: [
          {
            type: 'Feature',
            geometry: { type: 'Point', coordinates: [2.3522, 48.8566] },
            properties: { name: 'Paris', country: 'France', type: 'city' },
          },
        ],
      });
    },
  });
  return { places, asked };
}

test('MCP place names go to the Photon the operator chose', async () => {
  const usual = services('https://photon.example.test/api/');
  const paris = await usual.places.resolve('Paris');
  assert.deepEqual(paris.point, { lat: 48.8566, lon: 2.3522 });
  assert.deepEqual(usual.asked, ['localhost:4173', 'photon.example.test']);
});

test('an empty PHOTON_URL keeps MCP place names on the app server', async () => {
  const off = services('');
  await assert.rejects(off.places.resolve('Paris'), /Geocode HTTP 503/);
  assert.deepEqual(off.asked, ['localhost:4173']);
});
