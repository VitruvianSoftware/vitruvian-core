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

// Reproduction: a visible view row whose sheet is still loading must keep
// whenSettled() waiting, even when its flat fallback is already packed.
import assert from 'node:assert/strict';
import * as Cesium from 'cesium';
import test from 'node:test';
import { createCesiumDraw } from './draw.js';
import { iconAtlas } from '../../data/iconAtlas.js';
import { AIRCRAFT_VIEWS } from '../../data/aircraftViews.js';
import { fakeDrawScene } from '../../testSupport/fakeDrawScene.mjs';

const AT = Cesium.Cartesian3.fromDegrees(4.1, 51.95, 2);

test('a view row waits on its loading sheet even once its fallback is ready', () => {
  const part = createCesiumDraw({
    scene: fakeDrawScene(),
    report: (e) => assert.fail(e),
  });
  const draw = part.port;
  draw.views(AIRCRAFT_VIEWS.id, AIRCRAFT_VIEWS.sheet);
  const set = draw.icons({ id: 'pending-sheet' });
  set.set([
    {
      id: 'a',
      pos: { x: AT.x, y: AT.y, z: AT.z },
      image: {
        views: AIRCRAFT_VIEWS.id,
        first: 0,
        fallback: 'pending-sheet-fallback.png',
      },
      size: [32, 32],
      rotationMode: 'course',
      course: 30,
    },
  ]);
  const record = part.sets.get('pending-sheet');
  const rows = record.gpu.set;
  const fallback = rows.imageNear(rows.row('a'));
  assert.ok(fallback >= 0, 'the fallback has an atlas slot');
  // The fallback is packed (Node packs nothing: mark its rectangle drawn).
  iconAtlas.rects[fallback * 4 + 2] = 1;
  assert.equal(record.host.viewsState(), 'loading', 'the sheet still loads');
  assert.equal(record.gpu.imageState(), 'loading');
  // Control: once the sheet fails for good, the ready fallback is final.
  record.host._viewsFrom[0] = record.host._views(0);
  record.host._viewEntry[0] = {
    state: 'failed',
    texture: null,
    listeners: new Set(),
  };
  assert.equal(record.gpu.imageState(), 'settled');
  set.dispose();
});
