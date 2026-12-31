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

import {
  APPLICATION_LAYER_METADATA,
  composeApplicationCatalog,
} from './composeCatalog.js';
import { createApplicationFlights } from './layers/flights.js';
import { createApplicationMilitary } from './layers/militaryFlights.js';
import { createApplicationVessels } from './layers/aisLiveVessels.js';
import { createApplicationCctv } from './layers/cctv.js';
import { createApplicationTraffic } from './layers/traffic.js';
import { createApplicationBikeshare } from './layers/bikeshare.js';
import { createApplicationTransit } from './layers/transit.js';
import { createApplicationRail } from './layers/rail.js';
import { createApplicationSatellites } from './layers/satellites.js';
import { createGnssIntegrityLayer } from '../layers/gnss/index.js';

export { APPLICATION_LAYER_METADATA };

const DEFAULT_LAYER_FACTORIES = Object.freeze({
  flights: createApplicationFlights,
  military: createApplicationMilitary,
  vessels: createApplicationVessels,
  cctv: createApplicationCctv,
  traffic: createApplicationTraffic,
  bikeshare: createApplicationBikeshare,
  transit: createApplicationTransit,
  rail: createApplicationRail,
  satellites: createApplicationSatellites,
  'gnss-integrity': createGnssIntegrityLayer,
});

/** Construct the current catalog without choosing any source provider.
 * Scene engines remain page-owned; layers and classification have this app's lifetime.
 * The manager owns layer destruction, while abort releases classification even if startup fails.
 * `placement`, a host-supplied placement provider (../data/placementProvider.js),
 * places live aircraft, vessels, transit and trains; without one each layer
 * uses its own motion.
 * `seaSurface`, a moving sea surface live vessels' models float on
 * (`seaSurface` in ../data/fleetModelInstances.js), or null for level models.
 * `perimeterOptions: { inciweb: false }` leaves the Fire Perimeters cards
 * without InciWeb links, and the layer never asks InciWeb.
 * `contactModels`: the models a Flights contact may bring of its own, by
 * key (`contactModelSpecs` in ../layers/flights/modelSpec.js), or null.
 * `layerFactories`: a host's own constructors for the Flights, Military,
 * Vessels, Traffic, Transit, Rail, Satellites, Bikeshare, CCTV and GNSS
 * Integrity layers (`flights`, `military`, `vessels`, `traffic`, `transit`,
 * `rail`, `satellites`, `bikeshare`, `cctv`, `gnss-integrity`), each called
 * with the arguments this catalog's own constructor takes, and with
 * `placementProvider`, the provider the layer's guarded `placement` was made
 * from (`placement` here), for a host that guards it itself; each returns a
 * layer of the same shape. A layer without one is built by this catalog's own.
 */
export function createApplicationCatalog(options) {
  return composeApplicationCatalog({
    ...options,
    defaultLayerFactories: DEFAULT_LAYER_FACTORIES,
  });
}
