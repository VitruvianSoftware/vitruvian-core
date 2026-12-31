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

/**
 * Directions over the application's shared scene owners; its cards go to the
 * world overlay.
 */
import * as credits from '../../data/dataCredits.js';
import * as render from '../../renderGovernor.js';
import * as sprites from '../../data/spriteOrder.js';
import * as picking from '../../data/pickRegistry.js';
import * as camera from '../../cameraVerbs.js';
import { createGroundFloor } from '../../services/groundFloor.js';
import * as input from '../../data/inputOwnership.js';
import { createDirectionsLayer } from '../../layers/directions/index.js';
import { overlayHost } from './overlayHost.js';

const directionsServices = Object.freeze({
  credits,
  render,
  sprites,
  picking,
  camera,
  input,
});

/**
 * @param {object} options
 * @param {object} options.source Where its routes come from.
 * @param {object} options.surface The application's surface services, for the
 *   terrain heights its markers and dots stand on.
 * @param {object} [options.overlayHost] Where its cards go; the application's
 *   world overlay by default.
 */
export function createApplicationDirections({
  source,
  surface,
  overlayHost: host = overlayHost,
}) {
  if (!surface?.terrain) throw new TypeError('Directions requires terrain');
  // Terrain only, on a floor of its own: a dot keeps the height it was given,
  // and one read off the scene's 3D tiles would float once the map is switched.
  const ground = createGroundFloor({ terrain: surface.terrain });
  return createDirectionsLayer({
    services: { ...directionsServices, ground },
    source,
    overlayHost: host,
  });
}
