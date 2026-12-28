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
 * An application's own hooks on Context ▸ Areas (createApplicationTools'
 * `areaPageSection`): `pageSection({ element, area, signal })` draws into an
 * element on each area's page, after Run a workflow here, where `area` is
 * `{ id, source, title, geometry }` and `signal` aborts when the page moves
 * to another area or goes. `api.setAttention(on)` shows a dot on the Areas
 * tab ("something new here") until the application clears it.
 * `layerDetail(layerId)` gives how a layer's row in What's inside now opens:
 * `{ fields?, row?, action?, component? }` (see src/data/areaLayerDetail.js),
 * or null for Core's plain list of the items. `action` is a button at the
 * list's head that gets the items listed. `component` is drawn in the opened row
 * in place of bars and list, with `{ records, geometry, area, layerId }`
 * (`area` is `{ id, source, title }`). `destroy`
 * takes them all away. `picturePage` is the component drawn on the page of a
 * picture the application places (`importPictures`), with its `file`.
 */
export function installAreaHost(
  areas,
  { pageSection = null, layerDetail = null, picturePage = null } = {},
) {
  areas.setPageSection(pageSection);
  areas.setLayerDetail(layerDetail);
  areas.setPicturePage(picturePage);
  return {
    api: { setAttention: (on) => areas.setAttention(on) },
    destroy() {
      areas.setPageSection(null);
      areas.setLayerDetail(null);
      areas.setPicturePage(null);
      areas.setAttention(false);
    },
  };
}
