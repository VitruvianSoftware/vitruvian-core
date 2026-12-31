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

import { createControls } from './controls.js';
import { createCatalog } from './catalog.js';
import { createCockpitSubject } from './cockpitSubject.js';
import { createLabels } from './labels.js';
import { createOrbits } from './orbits.js';
import { createRendering } from './rendering.js';
import { createTracking } from './tracking.js';
import { createTesting } from './testing.js';
import { createInteraction } from './interaction.js';
import { issStationDescription } from './issStation.js';
import { createStationPanel } from './stationPanel.js';
import { createIssModel } from './issModel.js';
import { createTiangongModel } from './tiangongModel.js';
import { createSatelliteViewSprites } from './viewSprites.js';
import { tiangongStationDescription } from './tiangongStation.js';
import { createLifecycle } from './lifecycle.js';
import { createIngestion } from './ingestion.js';
import { createRecords } from './records.js';
import { createPositionsClient } from './positionsClient.js';
import { createState } from './state.js';

/** Construct one layer with its own scene state and supplied application services. */
export function createSatellitesLayer({
  services,
  source,
  resolveAsset = (url) => url,
  extraGroups = null,
}) {
  if (typeof source?.readGroup !== 'function')
    throw new TypeError('A satellites source is required');
  const state = createState({ services });
  const parts = {};
  const mergedExtraGroups = [
    ...(Array.isArray(source?.extraGroups) ? source.extraGroups : []),
    ...(Array.isArray(extraGroups) ? extraGroups : []),
  ];
  const context = {
    state,
    services,
    parts,
    source,
    extraGroups: mergedExtraGroups,
  };
  parts.controls = createControls(context);
  parts.catalog = createCatalog(context);
  parts.labels = createLabels(context);
  parts.orbits = createOrbits(context);
  // Nearby's positions, propagated off the main thread (positionsWorker.js).
  parts.positions = createPositionsClient(context);
  parts.records = createRecords(context);
  parts.rendering = createRendering(context);
  // The stations drawn as models up close; the other parts ask
  // stationModels.js which station an entry belongs to.
  parts.issModel = createIssModel({ ...context, resolveAsset });
  parts.tiangongModel = createTiangongModel({ ...context, resolveAsset });
  parts.stationModels = [parts.issModel, parts.tiangongModel];
  parts.viewSprites = createSatelliteViewSprites({ ...context, resolveAsset });
  parts.stationHandoff = (noradId) =>
    parts.viewSprites?._stationHandoff?.(noradId) ?? null;
  parts.stationPanel = createStationPanel({
    ...context,
    stations: [
      issStationDescription(context),
      tiangongStationDescription(context),
    ],
  });
  parts.tracking = createTracking(context);
  parts.testing = createTesting(context);
  parts.interaction = createInteraction(context);
  parts.lifecycle = createLifecycle(context);
  parts.ingestion = createIngestion(context);
  parts.cockpit = createCockpitSubject(context);
  const layer = Object.assign(
    {},
    parts.controls.methods,
    parts.cockpit.methods,
    parts.stationPanel.methods,
    parts.lifecycle.methods,
    parts.ingestion.methods,
    {
      createIssOverlayEntry: parts.labels.createIssOverlayEntry,
      getNextIssPass: parts.orbits.getNextIssPass,
      getNextSatellitePass: parts.orbits.getNextSatellitePass,
      resolveSatelliteForPass: parts.orbits.resolveSatelliteForPass,
      getAnalystRecords: parts.records.getAnalystRecords,
      getNearbyRecords: parts.records.getNearbyRecords,
      getViewRecords: parts.records.getViewRecords,
      describeSatellite: parts.records.describeSatellite,
      groundTrack: parts.records.describeGroundTrack,
      findSatelliteOrbitTrackInTle: parts.orbits.findSatelliteOrbitTrackInTle,
      getSatelliteOrbitTrack: parts.orbits.getSatelliteOrbitTrack,
    },
  );
  Object.defineProperty(layer, 'testing', { value: parts.testing });
  return layer;
}
export { ISS_OVERLAY_SOURCE_ID, ISS_OVERLAY_SOURCE_OPTIONS } from './policy.js';
export { createSatelliteSource } from './source.js';
