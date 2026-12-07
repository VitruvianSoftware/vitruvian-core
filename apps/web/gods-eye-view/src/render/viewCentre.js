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

import { toLonLatH } from '../geo/ellipsoid.js';
import { canvasOf, findQuery } from './rendererOf.js';

/**
 * The ground under the middle of `host`'s canvas, where its query port's pick
 * meets the ellipsoid: degrees and the ECEF `position`; null without a sized
 * canvas or a query port, or over sky.
 * @param {object} host
 * @returns {{ lon: number, lat: number, position: object } | null}
 */
export function groundAtViewCentre(host) {
  const canvas = canvasOf(host);
  const width = canvas?.clientWidth || canvas?.width;
  const height = canvas?.clientHeight || canvas?.height;
  if (!(width > 0) || !(height > 0)) return null;
  const query = findQuery(host);
  if (typeof query?.pickEllipsoid !== 'function') return null;
  const position = query.pickEllipsoid(width / 2, height / 2);
  const ground = position ? toLonLatH(position) : null;
  return ground ? { lon: ground.lon, lat: ground.lat, position } : null;
}
