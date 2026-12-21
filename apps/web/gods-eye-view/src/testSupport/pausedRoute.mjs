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

import { registerHooks } from 'node:module';
import { Event } from 'cesium';
export * from 'cesium';

globalThis.document ??= { createElement: () => ({}) };
export class CesiumWidget {
  constructor(container) {
    container.widget = this;
    this.tilesLoadedOnFirstFrame = container.tilesLoadedOnFirstFrame;
    this.useDefaultRenderLoop = true;
    this.renders = 0;
    this.destroyed = false;
    const preRender = new Event();
    const tileLoadProgressEvent = new Event();
    this.scene = {
      preRender,
      postRender: new Event(),
      // As Cesium's: a request stands until the next frame starts drawing.
      requestRender() {
        this._renderRequested = true;
      },
      globe: { tilesLoaded: true, tileLoadProgressEvent },
      imageryLayers: { addImageryProvider: () => ({}) },
      screenSpaceCameraController: {},
      camera: { frustum: {} },
      fog: {},
    };
    this.camera = { lookAt() {}, setView() {} };
    // Entities settle as Cesium reports it: the clock may animate once their
    // geometry is in, the cluster is ready once every billboard image is.
    this.clock = { canAnimate: true };
    this.dataSourceDisplay = {
      defaultDataSource: { clustering: { ready: true } },
    };
    this.entities = {
      values: [],
      add(entity) {
        this.values.push(entity);
        return entity;
      },
      removeAll() {
        this.values.length = 0;
      },
    };
  }
  isDestroyed() {
    return this.destroyed;
  }
  destroy() {
    this.destroyed = true;
  }
  resize() {}
  render() {
    this.renders++;
    this.scene._renderRequested = false;
    this.scene.preRender.raiseEvent(this.scene);
    // The first frame queues imagery for the camera view after preRender.
    if (this.renders === 1)
      this.scene.globe.tilesLoaded = this.tilesLoadedOnFirstFrame;
    this.scene.postRender.raiseEvent(this.scene);
  }
  /** One requestAnimationFrame tick of CesiumWidget's default loop. */
  tick() {
    if (!this.destroyed && this.useDefaultRenderLoop) this.render();
  }
}

export const TileMapServiceImageryProvider = { fromUrl: async () => ({}) };
export const buildModuleUrl = () => '';

const renderer = new URL('../render/cesium/cardPreviews.js', import.meta.url)
  .href;
registerHooks({
  resolve(specifier, context, next) {
    if (specifier === 'cesium' && context.parentURL === renderer)
      return { url: import.meta.url, shortCircuit: true };
    return next(specifier, context);
  },
});
export const from = { code: '', lat: 51.47, lon: -0.45 };
export const to = { code: '', lat: 40.64, lon: -73.78 };

export async function pausedRoute({ tilesLoaded = true } = {}) {
  globalThis.matchMedia = () => ({ matches: true });
  const { cesiumCardPreviews } = await import(renderer);
  const container = { tilesLoadedOnFirstFrame: tilesLoaded };
  const preview = cesiumCardPreviews.route(container, {
    from,
    to,
    at: { lat: 52, lon: -20 },
  });
  const { widget } = container;
  preview.setActive(false);
  await new Promise((r) => setImmediate(r));
  widget.tick();
  return { preview, widget };
}
