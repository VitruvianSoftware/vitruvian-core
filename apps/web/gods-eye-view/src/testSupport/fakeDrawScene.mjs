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

import * as Cesium from 'cesium';

/**
 * A scene with what a draw set touches: primitives (`added`), a render count,
 * the camera and frame time; `events` adds the pre/post-render events and the
 * ground-height hooks that lines and clamped icons use; `mode` sets the
 * frame's scene mode.
 */
export function fakeDrawScene({ timeMs, mode, events = false } = {}) {
  const added = [];
  return {
    added,
    renders: 0,
    ...(events
      ? {
          postRender: new Cesium.Event(),
          preRender: new Cesium.Event(),
          updateHeight: () => () => {},
          getHeight: () => undefined,
        }
      : {}),
    camera: { positionWC: new Cesium.Cartesian3(2e7, 0, 0) },
    frameState: {
      ...(mode === undefined ? {} : { mode }),
      time:
        timeMs === undefined
          ? Cesium.JulianDate.now()
          : Cesium.JulianDate.fromDate(new Date(timeMs)),
    },
    primitives: {
      add: (primitive) => (added.push(primitive), primitive),
      remove: (primitive) => {
        const at = added.indexOf(primitive);
        if (at >= 0) added.splice(at, 1);
        return at >= 0;
      },
      length: 0,
    },
    requestRender() {
      this.renders += 1;
    },
    isDestroyed: () => false,
  };
}
