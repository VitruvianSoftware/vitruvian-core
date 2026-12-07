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
import { bindFakeDraw } from '../testSupport/fakeDrawPort.mjs';
import { aircraftViewRef } from './aircraftViews.js';
import {
  createTrackedAircraftIcon,
  trackedIconColor,
} from './trackedAircraftIcon.js';

// Once its 3D model draws the contact, Flights and Military
// make the tracked icon transparent (trackedIconColor(color, 0)) and keep it
// shown. A transparent icon must not stay pickable: the GPU icon shader
// paints a pick proxy opaque whatever the row's alpha
// (iconSetPrimitive.js: `if (v_proxy > 0.5) color = vec4(1.0);`).
test('a transparent tracked view icon carries no live pick proxy', () => {
  const viewer = {};
  const listeners = new Set();
  const frame = {
    requestRender() {},
    on(_phase, cb) {
      listeners.add(cb);
      return () => listeners.delete(cb);
    },
  };
  const { draw } = bindFakeDraw(viewer, { frame });
  const tick = () => {
    for (const cb of [...listeners]) cb({});
  };
  const icon = createTrackedAircraftIcon({
    viewer: () => viewer,
    setPrefix: 'flights',
  });
  let modelOwnsVisual = false;
  const base = Object.freeze([1, 0.8, 0.2, 1]);
  icon.show({
    id: 'abc123',
    image: aircraftViewRef('airliner'),
    sprite: { width: 28, height: 28, scale: 1, scaleByDistance: undefined },
    position: () => ({ x: 1, y: 2, z: 3 }),
    rotation: () => 0,
    course: () => 45,
    color: () => (modelOwnsVisual ? trackedIconColor(base, 0) : base),
  });
  const set = draw.find('flights-tracked-icon:');
  tick();
  assert.ok(set.items.get('abc123').pickProxy, 'visible sprite: proxy on');
  modelOwnsVisual = true;
  tick();
  const item = set.items.get('abc123');
  assert.equal(item.color[3], 0, 'the model owns the visual');
  const pickable = item.show !== false && Boolean(item.pickProxy?.size?.[0]);
  assert.equal(
    pickable,
    false,
    'a fully transparent tracked icon still has an active pick proxy',
  );
  icon.dispose();
});
