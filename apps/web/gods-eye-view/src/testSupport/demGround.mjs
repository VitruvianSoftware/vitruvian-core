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

import { createGroundFloor } from '../services/groundFloor.js';

/** A DEM-only ground service whose terrain counts reads; `warm(cell)` picks the `lat,lon` cells that answer. */
export function demGround(warm = () => true) {
  const terrain = {
    reads: 0,
    cachedRealEllipsoidalGround(lat, lon) {
      terrain.reads++;
      const cell = `${lat},${lon}`;
      if (!warm(cell)) return null;
      let hash = 0;
      for (const character of cell)
        hash = (Math.imul(hash, 31) + character.charCodeAt(0)) | 0;
      return (hash % 4000) / 10;
    },
    resolveEllipsoidalGround: async () => {},
  };
  const ground = createGroundFloor({ terrain });
  ground.setMeshFloorPreferred(false);
  return { ground, terrain };
}
