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

import { createVesselLayer } from '../../layers/vessels/index.js';
import * as context from '../../data/contextStore.js';
import * as trails from '../../data/trailRenderer.js';
import * as labels from '../../data/detectionDraw.js';
import * as picking from '../../data/pickRegistry.js';
import * as overlay from '../../overlays/worldOverlay.js';
import * as geoid from '../../data/geoid.js';
import * as sprites from '../../data/spriteOrder.js';
import * as focus from '../../data/focusDeemphasis.js';
import * as worldFocus from '../../worldFocus.js';
import * as render from '../../renderGovernor.js';
import * as readouts from '../../hudReadouts.js';
import { fleetModelServices } from './fleetModels.js';

/**
 * The terrain a vessel layer reads its water levels from, out of the
 * application's surface services, or null without them. The terrain
 * service's own heights, not the rendered-mesh floor aircraft read: on the
 * water that can be a moored boat or a bridge.
 * @param {object|null} surface
 * @returns {object|null}
 */
export function vesselGround(surface) {
  const terrain = surface?.terrain;
  if (
    typeof terrain?.cachedRealEllipsoidalGround !== 'function' ||
    typeof terrain?.resolveEllipsoidalGround !== 'function'
  )
    return null;
  return {
    cachedRealEllipsoidalGround: terrain.cachedRealEllipsoidalGround,
    cachedRealOrthometricGround: terrain.cachedRealOrthometricGround,
    resolveEllipsoidalGround: terrain.resolveEllipsoidalGround,
  };
}

/**
 * Construct one layer using the application scene owners and a supplied
 * source. `displayParams` reads the Flights layer's DISPLAY-rail 3D
 * preference, under which nearby vessels are drawn as fleet models.
 * `placement`: a host-supplied placement for its live vessels, or null.
 * `seaSurface`: a moving sea surface the vessels' models float on, or null
 * (`seaSurface` in ../../data/fleetModelInstances.js).
 * `surface`: the application's surface services. With them, vessels on lakes
 * and rivers are drawn at the water's own level (without, on the geoid), and
 * coast stations stand on, and SAR aircraft fly over, their drawn ground
 * (`groundFloor`, sampled on the drawn 3D tiles by `meshFloor`; without it
 * they are drawn over the sea surface).
 */
export function createApplicationVessels({
  source,
  placement = null,
  options = {},
  displayParams = null,
  resolveAsset,
  seaSurface = null,
  surface = null,
}) {
  const ground = vesselGround(surface);
  return createVesselLayer({
    source,
    options,
    services: {
      ground,
      context,
      trails,
      labels,
      picking,
      overlay,
      geoid,
      sprites,
      focus,
      worldFocus,
      render,
      readouts,
      placement,
      groundFloor: surface?.groundFloor ?? null,
      meshFloor: surface?.meshFloor ?? null,
      fleet: fleetModelServices({
        display: displayParams,
        ...(resolveAsset ? { resolveAsset } : {}),
        seaSurface,
      }),
    },
  });
}
