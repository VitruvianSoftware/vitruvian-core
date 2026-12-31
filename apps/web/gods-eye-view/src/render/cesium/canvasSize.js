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
 * @module render/cesium/canvasSize
 * @description A scene's canvas size in CSS pixels, read once a tick.
 *
 * Chrome makes an object for every `clientWidth` or `clientHeight` read, and
 * a frame asks for the size hundreds of times: each camera pose asked for,
 * each point projected. The renderer's ports keep the size as a tick starts
 * (`keepCanvasSize`) and drop it as it ends (`dropCanvasSize`); between ticks
 * every read is the canvas's own, so a resize is never missed.
 */

const sizes = new WeakMap();

/**
 * Read the scene's canvas size and answer it until `dropCanvasSize`.
 * @param {{canvas?: {clientWidth: number, clientHeight: number}}} scene
 */
export function keepCanvasSize(scene) {
  const canvas = scene.canvas;
  if (!canvas) return;
  let size = sizes.get(scene);
  if (!size) {
    size = { clientWidth: 0, clientHeight: 0, kept: false };
    sizes.set(scene, size);
  }
  size.clientWidth = canvas.clientWidth;
  size.clientHeight = canvas.clientHeight;
  size.kept = true;
}

/** Read the canvas itself again from now on. */
export function dropCanvasSize(scene) {
  const size = sizes.get(scene);
  if (size) size.kept = false;
}

/**
 * The size to read: the one kept this tick, else the canvas.
 * @returns {{clientWidth: number, clientHeight: number}}
 */
export function canvasSizeOf(scene) {
  const size = sizes.get(scene);
  return size?.kept ? size : scene.canvas;
}
