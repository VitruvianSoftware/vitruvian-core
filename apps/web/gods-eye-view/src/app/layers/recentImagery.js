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

import { createRecentImageryLayer } from '../../layers/recentImagery/index.js';
import { createRecentImageryRenderer } from '../../layers/recentImagery/rendering.js';
import { createSiteCloudLoader } from '../../layers/recentImagery/siteCloud.js';
import { createThumbnailLoader } from '../../layers/recentImagery/thumbnails.js';
import { governorRequestRender } from '../../renderGovernor.js';
import { worldTimeFor } from '../../time/worldClock.js';

const imageryTime = worldTimeFor('recent-imagery');

/** Construct imagery presentation over one explicitly supplied acquisition source. */
export function createApplicationRecentImagery({ source }) {
  const layer = createRecentImageryLayer({
    catalog: { search: (...args) => source.search(...args) },
    tenMetre: Boolean(source.cog),
    renderer: createRecentImageryRenderer({
      requestRender: governorRequestRender,
      tileTemplate: (...args) => source.getTileTemplate(...args),
      cog: source.cog,
      creditFor: (candidate) =>
        source.creditFor?.(candidate) ||
        source.credit ||
        source.label ||
        'Imagery',
    }),
    thumbnails: createThumbnailLoader({
      requestThumbnail: (...args) => source.getThumbnail(...args),
    }),
    ...(source.measureCloud && {
      siteCloud: createSiteCloudLoader({
        measure: (...args) => source.measureCloud(...args),
      }),
    }),
    now: () => new Date(imageryTime()),
  });
  // A kept run's panel fetches day pictures the way the layer does.
  layer.requestThumbnail = (...args) => source.getThumbnail(...args);
  const release = source.acquire?.();
  const destroy = layer.destroy.bind(layer);
  layer.destroy = (...args) => {
    try {
      return destroy(...args);
    } finally {
      release?.();
    }
  };
  return layer;
}
