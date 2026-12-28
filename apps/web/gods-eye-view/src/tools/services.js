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
 * The default services Core's tools read: the layers' portable source
 * factories and the application request services. `fetchImpl` must resolve
 * the sources' relative `/api/...` paths; in a browser the page's own fetch
 * does, and elsewhere a caller supplies a resolving fetch. `appUrl` is the
 * address the app is served from; `app.fetch` requests the app's own paths.
 * `panelKey`, when the panel is offered, is the key its page carries, which
 * the panel's requests must include.
 */

import { createBundledCableSource } from '../layers/submarineCables/bundledSource.js';
import {
  createToolServicesCore,
  createImageryService,
} from './servicesCore.js';

export { createImageryService };

/**
 * Construct every service Core's tools read. `keylessGeocoder` (e.g.
 * `createPhotonGeocoder`) looks place names up when the app's own route says
 * it has no geocoder; none, the default, sends them nowhere else. `language()`
 * is the page's language: `/api/geocode` (Nominatim) answers addresses in it;
 * the keyless lookup ignores it.
 */
export function createToolServices({ cables, ...options }) {
  if (typeof options.fetchImpl !== 'function')
    throw new TypeError('A fetch implementation is required');
  return createToolServicesCore({
    ...options,
    cables:
      cables ?? createBundledCableSource({ fetchImpl: options.fetchImpl }),
  });
}
