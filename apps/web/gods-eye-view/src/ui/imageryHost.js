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

import { shallowRef } from 'vue';

/**
 * Where Recent Imagery's readout body shows while a live run's panel is open
 * in Context ▸ Runs (RecentImageryRunPanel.vue); null puts it back in its
 * Context list (ContextView.vue moves it).
 * @type {import('vue').ShallowRef<HTMLElement | null>}
 */
export const runImageryHost = shallowRef(null);

/**
 * How a kept imagery run asks for a day's picture: the layer's own thumbnail
 * request `(candidate, box, {size, signal}) => Promise<Response>`, set by the
 * Recent Imagery workflow while it is installed. Null: kept days show no
 * pictures. It is the only network call a kept run's panel makes.
 * @type {import('vue').ShallowRef<?Function>}
 */
export const keptThumbnailRequest = shallowRef(null);
