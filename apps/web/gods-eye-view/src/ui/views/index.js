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

import SceneChromeView from './SceneChromeView.vue';
import {
  CORE_APPLICATION_VIEWS,
  mountApplicationViews as mountCoreViews,
} from './mount.js';

/**
 * Application views by name, with the default `SceneChromeView` (including the
 * default `Omnibar`) bound to `scene-chrome`. A page places each one with a
 * host element, `<div class="gev-view" data-gev-view="NAME"></div>`
 * (`display: contents`), where the view's markup belongs.
 */
export const APPLICATION_VIEWS = Object.freeze({
  ...CORE_APPLICATION_VIEWS,
  'scene-chrome': SceneChromeView,
});

/**
 * Render every application view into its host using `APPLICATION_VIEWS` by
 * default. Optional `views` overrides or extends individual view components.
 * @param {Document} [doc] Page document.
 * @param {{omit?: string[], props?: Object<string, object>, views?: Object<string, object>}} [options]
 */
export function mountApplicationViews(
  doc = globalThis.document,
  { omit = [], props = {}, views = null, provide = null } = {},
) {
  return mountCoreViews(doc, {
    omit,
    props,
    views: views ? { ...APPLICATION_VIEWS, ...views } : APPLICATION_VIEWS,
    provide,
  });
}
