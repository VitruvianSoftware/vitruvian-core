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

import * as Cesium from 'cesium';
import * as context from '../data/contextStore.js';
import { createRendering } from '../layers/installations/rendering.js';
import { createNamedMarkers } from '../layers/installations/namedMarkers.js';
import { bindFakeCesiumScene } from './fakeCesiumScene.mjs';

/**
 * The Mapped Installations layer's rendering and named markers over a fake
 * scene, for tests: the given records, a camera above 0°, 0°, and the labels
 * the overlay was last handed. `ground` and `anchors` stand for the layer's
 * ground floor and floor warming (by default every floor is 0, warm). The
 * caller calls dispose() in its t.after.
 */
export function installationsLayerHarness(
  t,
  records,
  {
    selectedId = null,
    scene = {},
    ground = { floorAltitudeM: () => 0, cachedGroundFloor: () => 0 },
    anchors = {},
  } = {},
) {
  const previousWindow = globalThis.window;
  globalThis.window = new EventTarget();
  const state = {
    enabled: true,
    selectedId,
    records,
    recordById: new Map(records.map((record) => [record.id, record])),
    renderedKeys: new Map(),
    viewer: {
      camera: { positionWC: Cesium.Cartesian3.fromDegrees(0, 0, 1e6) },
      scene: {
        globe: { show: false },
        canvas: Object.assign(new EventTarget(), {
          clientWidth: 1280,
          clientHeight: 800,
        }),
        primitives: { add: (p) => p, remove() {} },
        ...scene,
      },
    },
  };
  const { draw } = bindFakeCesiumScene(state.viewer);
  t.mock.method(
    Cesium.SceneTransforms,
    'worldToWindowCoordinates',
    () => new Cesium.Cartesian2(640, 400),
  );
  let labels = [];
  let count = 0;
  // The boxes the overlay painted last frame for this layer's labels.
  const boxes = new Map();
  const services = {
    context,
    anchors,
    ground,
    render: { governorRequestRender() {} },
  };
  const parts = {};
  const ctx = {
    state,
    services,
    parts,
    overlayHost: {
      setEntries(_id, entries) {
        labels = entries;
        count++;
      },
      clearSource() {},
      setVisible() {},
      paintRect(_id, entryId) {
        return boxes.get(entryId) ?? null;
      },
    },
  };
  parts.rendering = createRendering(ctx);
  parts.rendering.attach(state.viewer);
  parts.namedMarkers = createNamedMarkers(ctx);
  return {
    state,
    parts,
    ctx,
    draw,
    boxes,
    get labels() {
      return labels;
    },
    published: () => count,
    dispose() {
      parts.namedMarkers.destroy();
      parts.rendering.clearRendered();
      parts.rendering.detach();
      if (previousWindow === undefined) delete globalThis.window;
      else globalThis.window = previousWindow;
    },
  };
}
