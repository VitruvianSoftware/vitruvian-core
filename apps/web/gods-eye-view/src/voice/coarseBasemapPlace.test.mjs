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

// A regional basemap view names coordinates, never a country guessed from
// overlapping country boxes (Iran's box covers Baghdad).
import test from 'node:test';
import assert from 'node:assert/strict';
import { createGevActionRunner } from './gevActions.js';
import { bindFakeCesiumCamera } from '../testSupport/fakeCameraPort.mjs';
import { fromRadians } from '../geo/ellipsoid.js';

const rad = (deg) => (deg * Math.PI) / 180;

test('a regional view over Baghdad gives coordinates and no guessed country', async (t) => {
  // The voice runner bounds its basemap wait with the window timers.
  const previousWindow = Object.getOwnPropertyDescriptor(globalThis, 'window');
  const host = new EventTarget();
  Object.assign(host, { setTimeout, clearTimeout });
  Object.defineProperty(globalThis, 'window', {
    configurable: true,
    value: host,
  });
  t.after(() => {
    if (previousWindow)
      Object.defineProperty(globalThis, 'window', previousWindow);
    else delete globalThis.window;
  });

  // 1 000 km up: a regional view, which is not reverse geocoded.
  const cartographic = {
    longitude: rad(44.36),
    latitude: rad(33.31),
    height: 1_000_000,
  };
  const viewer = bindFakeCesiumCamera({
    clock: { onTick: { addEventListener: () => () => {} } },
    scene: { canvas: { addEventListener() {}, removeEventListener() {} } },
    camera: {
      moveEnd: { addEventListener() {} },
      positionWC: fromRadians(
        cartographic.longitude,
        cartographic.latitude,
        cartographic.height,
      ),
      positionCartographic: cartographic,
      heading: 0,
      pitch: 0,
    },
  });
  // No place search is configured, so no geocoder answers.
  const runner = createGevActionRunner({
    viewer,
    styleManager: {},
    dataManager: {
      layers: new Map(),
      isEnabled: () => false,
      getAll: () => [],
    },
  });

  const result = await runner('get_entity_context', {
    scope: 'target',
    target: { lat: 33.31, lon: 44.36 },
  });
  const { basemap } = result.scene;
  assert.equal(basemap.viewScale, 'regional');
  assert.equal(basemap.place.country, null);
  assert.equal(
    basemap.place.formattedAddress,
    'Regional basemap view centered near 33.31, 44.36',
  );
});
