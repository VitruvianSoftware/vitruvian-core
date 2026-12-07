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
 * The bridge radar chart's tile fetchers: OpenFreeMap water and OpenSeaMap
 * sea marks. The application hands them to the Cockpit, whose tile cache
 * (cockpitChartTiles.js) calls them.
 */
import {
  createOpenFreeMapSource,
  decodeOpenFreeMapWater,
  registerOpenFreeMapProjection,
} from '../sources/openFreeMap.js';
import { OSM_OVERLAYS } from '../data/osmOverlays.js';
import { tileToBBox } from '../data/tomtomTiles.js';

/** The shared OpenFreeMap decode's view for the chart: water rings only. */
const WATER_PROJECTION = 'bridge-chart-water';

/**
 * The chart's network fetchers. Nothing is fetched until a tile is asked
 * for. Water comes through the OpenFreeMap source (its TileJSON resolved
 * once, its decoded tiles shared with traffic and installations); sea marks
 * from the Sea Marks overlay's own tile URL. A water tile that fails because
 * the TileJSON did says so (`sourceDown`), so the chart draws no water and
 * no land rather than land everywhere.
 * @param {{fetchImpl?: typeof fetch,
 *   decodeImage?: (blob: Blob) => Promise<object>}} [options]
 * @returns {{fetchWater: Function, loadSeamark: Function, clear: Function}}
 *   `clear` drops the water source's own decoded tiles.
 */
export function createChartTileSources({
  fetchImpl = (...args) => globalThis.fetch(...args),
  decodeImage = (blob) => globalThis.createImageBitmap(blob),
} = {}) {
  let water = null;
  const seaMarks = OSM_OVERLAYS.find((overlay) => overlay.id === 'sea-marks');
  return {
    async fetchWater(z, x, y, signal) {
      if (!water) {
        registerOpenFreeMapProjection(WATER_PROJECTION, decodeOpenFreeMapWater);
        water = createOpenFreeMapSource({
          projection: WATER_PROJECTION,
          fetchImpl,
        });
      }
      try {
        await water.getMetadata(signal);
      } catch (error) {
        if (error?.name === 'AbortError') throw error;
        // The TileJSON, so every water tile: the chart shows no water.
        throw Object.assign(
          new Error('Chart water unavailable', { cause: error }),
          {
            sourceDown: true,
          },
        );
      }
      const { tiles } = await water.fetchBounds(tileToBBox(z, x, y), {
        zoom: z,
        tiles: [{ z, x, y }],
        signal,
      });
      return tiles[0] ?? [];
    },
    async loadSeamark(z, x, y, signal) {
      const url = seaMarks.urlTemplate
        .replace('{z}', z)
        .replace('{x}', x)
        .replace('{y}', y);
      const response = await fetchImpl(url, { signal });
      if (!response.ok)
        throw new Error(`Sea-mark tile unavailable (HTTP ${response.status})`);
      return decodeImage(await response.blob());
    },
    clear() {
      water?.clear();
    },
  };
}
