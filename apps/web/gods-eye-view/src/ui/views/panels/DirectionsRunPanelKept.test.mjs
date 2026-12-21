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

// src/ui/views/panels/DirectionsRunPanelKept.test.mjs — a kept Directions run
// (restored after a reload) lists the turns it kept, read-only, without the
// layer's route or FLY.
import '../../../testSupport/registerDom.mjs';
import test from 'node:test';
import assert from 'node:assert/strict';
import { createPinia, setActivePinia } from 'pinia';
import { createApp, nextTick } from 'vue';
import DirectionsRunPanel from './DirectionsRunPanel.vue';

const KEPT = {
  route: [
    [-119.81, 39.53],
    [-119.98, 38.94],
  ],
  turns: [
    { type: 'depart', name: 'Main St', distanceM: 900, durationS: 60 },
    { type: 'arrive', distanceM: 0, durationS: 0 },
  ],
  distanceM: 94000,
  durationS: 4800,
  travel: 'car',
};

function mount(run) {
  document.body.replaceChildren();
  const pinia = createPinia();
  setActivePinia(pinia);
  const app = createApp(DirectionsRunPanel, { run });
  app.use(pinia);
  app.mount(document.body.appendChild(document.createElement('div')));
  return app;
}

test('a kept Directions run shows its kept route and turns', async (t) => {
  let fetched = 0;
  const realFetch = globalThis.fetch;
  globalThis.fetch = () => {
    fetched += 1;
    return Promise.reject(new Error('no network in a kept run'));
  };
  t.after(() => {
    globalThis.fetch = realFetch;
  });
  const app = mount({
    runId: 'r1',
    kept: true,
    liveOn: false,
    status: 'succeeded',
    keptView: KEPT,
  });
  t.after(() => app.unmount());
  await nextTick();
  const items = [...document.querySelectorAll('.directions-card__steps li')];
  assert.equal(items.length, 2);
  assert.match(items[0].textContent, /Main St/);
  // Read-only: turns are not buttons, and there is no FLY.
  assert.equal(document.querySelectorAll('button').length, 0);
  assert.equal(document.querySelector('[data-directions-fly]'), null);
  assert.equal(fetched, 0);
});

test('a kept run with no turns kept shows nothing', async (t) => {
  const app = mount({
    runId: 'r2',
    kept: true,
    liveOn: false,
    status: 'succeeded',
    keptView: null,
  });
  t.after(() => app.unmount());
  await nextTick();
  assert.equal(document.querySelector('[data-directions-run]'), null);
});
