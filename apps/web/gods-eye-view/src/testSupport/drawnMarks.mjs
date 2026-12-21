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

// Shapes drawn the way the browser draws them, for tests: each click is a
// globe pick (an ECEF point turned back into degrees, as the resolver's
// pickWorldFromScreen does), the session's finished spec goes to a real
// annotation engine, and the board's mark is what Draw's rows and the Areas
// page read.
import { fromDegrees, toLonLatH } from '../geo/ellipsoid.js';
import { createAnnotationEngine } from '../annotations/annotationEngine.js';
import {
  addVertex,
  createDrawSession,
  finishSpec,
} from '../annotations/drawMode.js';

/** A click on the globe at `[lon, lat]` degrees, as the pick hands it over. */
export function pickAt([lon, lat]) {
  return toLonLatH(fromDegrees(lon, lat, 0));
}

/** A freehand stroke: `count` samples round a circle `radius` degrees wide. */
export function freehandStroke([lon, lat], radius = 0.05, count = 40) {
  return Array.from({ length: count }, (_, i) => {
    const angle = (2 * Math.PI * i) / count;
    return [lon + radius * Math.cos(angle), lat + radius * Math.sin(angle)];
  });
}

/**
 * The board's mark for one shape drawn through Draw: `shape` as the Draw
 * controls name it (`pin`, `line`, `rect`, `area`, `free`), `points` the
 * clicks (a rectangle's two corners, a freehand stroke's samples).
 */
export async function drawMark(shape, points, { label = '' } = {}) {
  const raf = globalThis.requestAnimationFrame;
  const caf = globalThis.cancelAnimationFrame;
  globalThis.requestAnimationFrame = () => 1;
  globalThis.cancelAnimationFrame = () => {};
  const renderer = {
    add() {},
    update() {},
    remove() {},
    sync() {},
    destroy() {},
  };
  const engine = createAnnotationEngine({ viewer: {}, renderer });
  try {
    const session = createDrawSession(shape);
    for (const point of points) addVertex(session, pickAt(point));
    const spec = finishSpec(session, { label });
    if (!spec) throw new Error(`the ${shape} cannot finish`);
    await engine.annotate([spec], { persist: true, flyTo: false });
    const [mark] = engine.list();
    if (!mark) throw new Error(`the board took no ${shape}`);
    return mark;
  } finally {
    engine.destroy?.();
    if (raf === undefined) delete globalThis.requestAnimationFrame;
    else globalThis.requestAnimationFrame = raf;
    if (caf === undefined) delete globalThis.cancelAnimationFrame;
    else globalThis.cancelAnimationFrame = caf;
  }
}
