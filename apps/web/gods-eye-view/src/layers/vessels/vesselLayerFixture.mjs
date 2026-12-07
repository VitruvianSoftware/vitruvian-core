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

// Shared fixture for the vessel-layer tests: a real vessel layer over a
// snapshot the test can replace, with spies on the HUD and the overlay host.
import { createVesselLayer } from './index.js';
import { createIconBook } from '../../render/motion/iconBook.js';
import { bindRenderer } from '../../render/rendererOf.js';

const noop = () => {};

/** One vessel observation off Kiel, its MMSI the id when the id is digits. */
export const observation = (id, extra = {}) => ({
  id,
  mmsi: /^\d+$/.test(id) ? id : '',
  reference: id,
  latitude: 54.5,
  longitude: 10.2,
  name: id,
  observedAtMs: 500,
  speedMps: 4,
  headingDeg: 180,
  courseDeg: 170,
  ...extra,
});

/** The latitude `nm` nautical miles north of the fixture's observations. */
export const north = (nm) => 54.5 + nm / 60;

/**
 * `panel`: told when the row changes, as the layer panel's handle is.
 * `groundFloor`: the drawn ground (src/services/groundFloor.js), or none;
 * `meshFloor`: the drawn 3D tiles' sampler, or none. `track(reference)`: the
 * source's track samples for a vessel, or none. `log.trail` is the trail's
 * last drawn body and `log.head` its last drawn head; `drawFrame()` runs the
 * handlers the layer put on the frame's `preRender`. `camera`: the viewer's
 * camera port (one that follows: `follow`, `followed`, `cancelFlight`), or
 * none; `query`, its query port (`project`, `projectMany`), or none;
 * `drawSet`, the icon book's draw set (its `id` names the drawn items), or
 * none.
 */
export async function setupVesselLayer(
  fleet,
  {
    panel = null,
    groundFloor = null,
    meshFloor = null,
    placement = null,
    track = null,
    camera = null,
    query = null,
    canvas = null,
    drawSet = null,
  } = {},
) {
  const log = { hud: [], entries: [], trail: [], head: null };
  // A viewer whose frame port runs the layer's preRender work on drawFrame.
  const viewer = {};
  const preRender = new Set();
  bindRenderer(viewer, {
    ...(camera && { camera }),
    ...(query && { query }),
    ...(canvas && { canvas }),
    frame: {
      on(name, handler) {
        if (name !== 'preRender') return noop;
        preRender.add(handler);
        return () => preRender.delete(handler);
      },
    },
  });
  let current = fleet;
  let at = 500;
  const layer = createVesselLayer({
    source: {
      async getSnapshot() {
        return {
          records: current,
          source: 'Fixture vessels',
          complete: true,
          stale: false,
          freshness: 'current',
          observedAtMs: at,
          transportStatus: 'live',
          rawRowCount: current.length,
        };
      },
      ...(track && {
        async getTrack(reference) {
          return { records: track(reference) };
        },
      }),
    },
    services: {
      context: {
        clearSelectedEntityContextForLayer: noop,
        registerEntityContext: () => null,
      },
      trails: {
        createTrail: () => ({
          setPositions: (positions) => {
            log.trail = positions;
          },
          setHead: (positions) => {
            log.head = positions;
          },
          clear: noop,
          destroy: noop,
          setVisible: noop,
        }),
      },
      labels: { formatKnots: (knots) => `${knots} kt` },
      picking: { unregisterPickOwner: noop },
      overlay: {
        setOverlayEntries: noop,
        setOverlaySourceVisible: noop,
        clearOverlaySource: noop,
      },
      readouts: { presentSelectedVessel: (value) => log.hud.push(value) },
      geoid: {},
      sprites: {},
      focus: {
        focusNowMs: (now) => now,
        getFocusTarget: () => null,
        focusPassIsNeeded: () => false,
        forgetSpriteFocus: noop,
      },
      worldFocus: { requestWorldFocus: noop },
      render: {
        holdContinuousRender: noop,
        releaseContinuousRender: noop,
        governorRequestRender: noop,
      },
      ...(groundFloor && { groundFloor }),
      ...(meshFloor && { meshFloor }),
      ...(placement && { placement }),
    },
  });
  const icons = createIconBook(drawSet);
  layer.testing._setVesselStateForTest({
    viewer,
    icons,
    panel,
  });
  layer.testing._setAisRuntimeForTest({
    now: () => 1000,
    setTimeout,
    clearTimeout,
  });
  layer.testing.vesselState._vesselOverlayHost = {
    setEntries: (id, entries) => log.entries.push(entries),
    setVisible: noop,
    clear: noop,
    clearSource: noop,
  };
  await layer.update();
  /** Replace the snapshot with `next`, observed at `time`, and update. */
  const refresh = async (next, time) => {
    current = next;
    at = time;
    await layer.update();
  };
  // The ids of the cards published with no ambient candidates: the
  // selected card only.
  const publishedCards = () => {
    log.entries.length = 0;
    layer.testing.parts.rendering.updateClusteredLabels([]);
    return (log.entries.at(-1) ?? []).map((entry) => entry.id);
  };
  const drawFrame = () => {
    for (const handler of [...preRender]) handler();
  };
  return {
    layer,
    viewer,
    icons,
    log,
    drawFrame,
    refresh,
    publishedCards,
    record: (id) =>
      layer.testing.vesselState.state.records.byId.get(id) ?? null,
  };
}
