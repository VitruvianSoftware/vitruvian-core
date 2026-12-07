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

import '../testSupport/registerDom.mjs';
import test from 'node:test';
import assert from 'node:assert/strict';
import { createRecentImageryPanel } from './recentImagery.js';
import { resetListCardMemory } from './kit/ContextListCard.vue';
import { createRecentImageryLayer } from '../layers/recentImagery/index.js';
import {
  BOX,
  fakeCatalog,
  fakeController,
  fakeRenderer,
  fakeThumbnails,
  manualTimers,
  settle,
} from '../layers/recentImagery/testDoubles.mjs';
import { bindFakeCesiumCamera } from '../testSupport/fakeCameraPort.mjs';
import { fakeGlobePort } from '../testSupport/fakeGlobePort.mjs';

const S18 = 'S30:2026-09-18';
const L16 = 'L30:2026-09-16';

test('clicking the shown pass after focusing another refreshes the readout', async (t) => {
  const list = document.createElement('div');
  list.id = 'context-list-recent-imagery';
  const body = document.createElement('div');
  body.id = 'recent-imagery-panel-body';
  list.append(body);
  document.body.append(list);

  const catalog = fakeCatalog();
  const thumbnails = fakeThumbnails();
  const timers = manualTimers();
  const layer = createRecentImageryLayer({
    catalog,
    thumbnails,
    renderer: fakeRenderer(),
    host: () => ({ collection: {}, kind: 'globe' }),
    now: () => new Date('2026-09-21T15:00:00Z'),
    setTimeoutImpl: timers.setTimeoutImpl,
    clearTimeoutImpl: timers.clearTimeoutImpl,
  });
  const viewer = {
    camera: {},
    scene: { canvas: { clientWidth: 1000 }, requestRender() {} },
  };
  bindFakeCesiumCamera(viewer, { globe: fakeGlobePort() });
  let readout;
  layer.init(viewer, { panel: { invalidate: () => readout?.update() } });
  layer.attachMapStackController(fakeController());
  readout = createRecentImageryPanel({
    container: body,
    layer,
    viewer,
    onPresence() {},
  });
  t.after(() => {
    readout.destroy();
    layer.destroy();
    list.remove();
    resetListCardMemory();
  });

  layer.enable();
  layer.setBox(BOX);
  catalog.resolveLast();
  await settle();
  thumbnails.setStatus(S18, 'present');
  thumbnails.setStatus(L16, 'present');
  layer.setVisibleRange(0, 3);
  const clickShownPass = () =>
    body.querySelector(`[data-key="${S18}"] .ri-card-open`).click();
  clickShownPass();
  await settle();
  assert.equal(layer.getSnapshot().pins.a.key, S18);
  layer.focus(layer.getSnapshot().candidates.findIndex((c) => c.key === L16));
  await settle();
  const details = () => body.querySelector('#ri-details').textContent;
  const previous = details();
  clickShownPass();
  await settle();
  assert.equal(layer.getSnapshot().pins.a.key, S18);
  assert.equal(layer.getSnapshot().focus.key, S18);
  assert.equal(body.querySelector('.ri-card.focused').dataset.key, S18);
  assert.notEqual(details(), previous);
});
