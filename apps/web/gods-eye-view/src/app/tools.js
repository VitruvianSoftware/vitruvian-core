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

import { createDataLibrary } from '../library/controller.js';
import { flyToLibraryExtent } from '../library/camera.js';
import { createLibraryBrowser } from '../ui/libraryBrowser.js';
import { useDataLibraryStore } from '../ui/stores/dataLibrary.js';
import { createApplicationToolsCore } from './toolsCore.js';

const DEFAULT_DATA_LIBRARY_FACTORIES = Object.freeze({
  createDataLibrary,
  flyToLibraryExtent,
  createLibraryBrowser,
  useDataLibraryStore,
});

/**
 * Attach scene tools, rendering listeners, Data Library (unless `library: false`)
 * and the application debug handle.
 *
 * Callers that disable the Data Library and want bundlers to exclude its
 * modules (and Parquet reader) completely may import
 * `createApplicationToolsCore` from `./toolsCore.js` instead.
 */
export function createApplicationTools(options) {
  return createApplicationToolsCore({
    ...options,
    dataLibraryFactories:
      options?.dataLibraryFactories ?? DEFAULT_DATA_LIBRARY_FACTORIES,
  });
}
