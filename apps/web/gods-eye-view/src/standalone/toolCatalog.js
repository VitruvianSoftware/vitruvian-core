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
 * The standalone tool catalog, composed the first time voice or a workflow
 * run needs it. Voice sees its surface of it (src/tools/surfaces.js); runs
 * see every tool, since a workflow may be built on one voice leaves out.
 */

import { getLocale } from '../i18n/index.js';
import { PHOTON_SETTING } from '../search/photonSetting.js';

const fetchImpl = (...args) => globalThis.fetch(...args);

let composed = null;
let voiceView = null;

/**
 * @param {{viewBounds?: () => string|null}} [options] The current view's box,
 *   which place names are looked up near (see src/tools/places.js). The
 *   first caller's applies to both views.
 */
function loadComposed({ viewBounds } = {}) {
  composed ??= Promise.all([
    import('../tools/index.js'),
    import('../tools/services.js'),
    import('../keylessGeocoder.js'),
  ]).then(
    ([
      { composeCatalog, coreTools, catalogForSurface },
      { createToolServices },
      { createPhotonGeocoder },
    ]) => ({
      catalogForSurface,
      catalog: composeCatalog({
        tools: coreTools,
        services: createToolServices({
          fetchImpl,
          appUrl: new URL(globalThis.document.baseURI).origin,
          viewBounds,
          language: getLocale,
          // The search box's own keyless lookup; null is the operator's
          // "no Photon".
          keylessGeocoder:
            PHOTON_SETTING === null
              ? null
              : createPhotonGeocoder({ fetchImpl, endpoint: PHOTON_SETTING }),
        }),
      }),
    }),
  );
  composed.catch(() => {
    composed = null;
  });
  return composed;
}

/** The catalog as voice offers it. */
export function loadToolCatalog(options) {
  voiceView ??= loadComposed(options).then(({ catalog, catalogForSurface }) =>
    catalogForSurface(catalog, 'voice'),
  );
  voiceView.catch(() => {
    voiceView = null;
  });
  return voiceView;
}

/** Every tool, for workflow runs (src/workflows/runs.js). */
export function loadWorkflowCatalog(options) {
  return loadComposed(options).then(({ catalog }) => catalog);
}
