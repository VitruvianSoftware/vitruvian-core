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

// "Richmond" over San Francisco resolves to the bundled Richmond District without a level.
import assert from 'node:assert/strict';
import test from 'node:test';
import { FEATURE_SOURCE_METHODS } from '../sources/featureSource.js';
import { createAnnotationResolver } from '../annotations/resolver.js';
import { bindFakeCesiumCamera } from '../testSupport/fakeCameraPort.mjs';
import { createVoiceAreas } from './areaActions.js';

function viewerAt(lat, lon, height) {
  return bindFakeCesiumCamera({
    camera: {
      positionCartographic: {
        latitude: (lat * Math.PI) / 180,
        longitude: (lon * Math.PI) / 180,
        height,
      },
    },
  });
}
function areasAt(viewer) {
  const featureSource = {};
  for (const m of FEATURE_SOURCE_METHODS) featureSource[m] = async () => null;
  const placeSearch = {
    async geocode() {
      return { place: null };
    },
    async textSearch() {
      return [];
    },
  };
  const annotationResolver = createAnnotationResolver({ featureSource });
  return createVoiceAreas({
    viewer,
    placeSearch,
    annotationResolver,
    findRegion: async () => null,
    findAdminCandidates: async () => [],
  });
}
test('Richmond over SF resolves to Richmond District without a level', async () => {
  const areas = areasAt(viewerAt(37.78, -122.48, 3000));
  const r = await areas.resolveAreaAction({ query: 'Richmond', draw: false });
  assert.equal(r.ok, true, r.error);
  assert.equal(r.name, 'Richmond District');
});
