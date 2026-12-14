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

import test from 'node:test';
import assert from 'node:assert/strict';
import { createRendering } from './rendering.js';
import * as context from '../../data/contextStore.js';
import { bindFakeDraw } from '../../testSupport/fakeDrawPort.mjs';

/** The renderer over one polygon record, with what it drew. */
function harness(record, selectedId = null) {
  globalThis.window ??= new EventTarget();
  const viewer = { scene: {}, camera: {} };
  const { draw } = bindFakeDraw(viewer, {
    globe: { isGlobeVisible: () => false },
  });
  const state = {
    enabled: true,
    selectedId,
    records: [record],
    recordById: new Map([[record.id, record]]),
    renderedKeys: new Map(),
    viewer,
  };
  const noop = () => {};
  const services = {
    ground: { floorAltitudeM: () => 0, cachedGroundFloor: () => 0 },
    anchors: {},
    render: { governorRequestRender: noop },
    context,
    picking: { registerPickOwner: noop, unregisterPickOwner: noop },
    maps: { subscribeMapStack: () => noop },
  };
  const parts = {
    viewport: { clearUnavailableRetry: noop },
    ingestion: { setInstallationStatus: noop },
    namedMarkers: { sync: noop },
  };
  parts.rendering = createRendering({ state, services, parts });
  parts.rendering.attach(viewer);
  const items = (set) => [...draw.set(state.sets[set].id).items.values()];
  return {
    state,
    render: () => parts.rendering.renderRecords(),
    dot: () => items('dots').find((item) => item.id === record.id),
    outlines: () => items('outlines'),
    selectedDots: () => items('selected'),
  };
}

const ring = [
  [-97, 30],
  [-96.99, 30],
  [-96.99, 30.01],
  [-97, 30],
];
const polygon = (extra) => ({
  id: 'osm:military:w1',
  kind: 'installation',
  class: 'military_land',
  name: 'Military area',
  latitude: 30.003,
  longitude: -96.993,
  footprints: [[ring]],
  outlineLines: [ring],
  ...extra,
});

test('a polygon answered ahead of the names pack is outlined with no dot at its provisional point', () => {
  const pending = polygon({ markerPending: true });
  const h = harness(pending);
  h.render();
  assert.ok(h.outlines().length > 0, 'the outline is drawn at once');
  assert.equal(h.dot().show, false);

  // The pack has loaded and the area is unnamed: its own point is its dot.
  const settled = polygon({ markerPending: false });
  h.state.records = [settled];
  h.state.recordById = new Map([[settled.id, settled]]);
  h.render();
  assert.equal(h.dot().show, true);
  assert.deepEqual(
    [h.dot().pos.lon, h.dot().pos.lat],
    [settled.longitude, settled.latitude],
  );
});

test('a selected polygon answered ahead of the names pack has no selected dot at its provisional point', () => {
  const pending = polygon({ markerPending: true });
  const h = harness(pending, pending.id);
  h.render();
  assert.equal(h.selectedDots().length, 0);
  assert.equal(h.dot().show, false);
});
