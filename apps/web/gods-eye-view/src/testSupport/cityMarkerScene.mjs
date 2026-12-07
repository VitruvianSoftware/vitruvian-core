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

import { bindRenderer } from '../render/rendererOf.js';
import { indexCities } from '../data/wikidataCities.js';
import { createCityMarkers } from '../layers/streetLevel/cityMarkers.js';

/** Paris and Lyon as city-pack rows: [name, lat, lon, population, country, wikidata]. */
export const CITY_ROWS = [
  ['Paris', 48.8566, 2.3522, 2_100_000, 'FR', 'Q90'],
  ['Lyon', 45.764, 4.8357, 520_000, 'FR', 'Q456'],
];

/**
 * City markers over a stand-in globe. `providers` are Street Level entries
 * ({on, def, instance}); the camera is `scene.camera.height` m up. Camera
 * flights are kept in `flights` (targets) and `flightOptions`.
 */
export function cityMarkerScene(
  t,
  {
    providers = [],
    own = null,
    rows = CITY_ROWS,
    height = 9_000_000,
    loadCityPack,
    linesHidden,
    groundHeight,
    flyTo,
    attach = true,
  } = {},
) {
  const camera = { height };
  const flights = [];
  const flightOptions = [];
  const sets = [];
  const makeSet = () => {
    const set = {
      show: false,
      items: null,
      set(items) {
        this.items = items;
      },
      dispose() {},
    };
    sets.push(set);
    return set;
  };
  const viewer = {};
  const unbind = bindRenderer(viewer, {
    camera: {
      pose: () => ({ height: camera.height }),
      on: () => () => {},
      flyTo: (target, options) => {
        flights.push(target);
        flightOptions.push(options);
      },
    },
    draw: { points: makeSet, icons: makeSet },
  });
  const cells = indexCities(rows);
  const state = {
    enabled: true,
    viewer: null,
    services: {},
    providers: new Map(
      providers.map((entry, i) => [entry.def?.id ?? String(i), entry]),
    ),
  };
  const markers = createCityMarkers({
    state,
    own,
    linesHidden,
    groundHeight,
    flyTo,
    loadCityPack: loadCityPack ?? (async () => ({ rows, cells })),
  });
  state.viewer = viewer;
  if (attach) markers.attach(viewer);
  t.after(() => {
    markers.destroy();
    unbind();
  });
  return {
    markers,
    state,
    viewer,
    camera,
    flights,
    flightOptions,
    sets,
    cells,
    points: () => sets.at(-1) ?? null,
    names: () => (markers.cities() ?? []).map((city) => city.name),
  };
}
