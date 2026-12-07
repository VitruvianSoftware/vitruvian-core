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

// src/ui/altitudeGraph.test.mjs — a flight card's altitude trace: a slim row
// shown only once the altitude has a history to draw.
import '../testSupport/registerDom.mjs';
import test from 'node:test';
import assert from 'node:assert/strict';
import { createApp, h, nextTick, reactive } from 'vue';
import AltitudeGraph from './views/panels/AltitudeGraph.vue';

function mount(t, props) {
  document.body.replaceChildren();
  const state = reactive(props);
  const app = createApp({ render: () => h(AltitudeGraph, { ...state }) });
  app.mount(document.body.appendChild(document.createElement('div')));
  t.after(() => app.unmount());
  return state;
}

const $ = (selector) => document.querySelector(selector);

test('compact: nothing while the altitude holds level, then one slim row once it moves', async (t) => {
  const state = mount(t, { altitudeM: 3050, tick: 0, compact: true });
  await nextTick();
  assert.equal(
    Boolean($('.altitude-graph')),
    false,
    'one reading: no history yet',
  );
  state.tick++;
  state.altitudeM = 3060;
  await nextTick();
  assert.equal(
    Boolean($('.altitude-graph')),
    false,
    'within the same 100 ft step: still level',
  );
  state.tick++;
  state.altitudeM = 3200;
  await nextTick();
  assert.equal(
    Boolean($('.altitude-graph--compact')),
    true,
    'a climb: the trace shows, compact',
  );
  assert.equal(Boolean($('.altitude-graph__scale')), false, 'no scale');
  assert.equal(Boolean($('.altitude-graph__foot')), false, 'no change line');
  assert.match($('.altitude-graph__now').textContent, /10,500 ft/);
});

test('the full graph draws from the first reading', async (t) => {
  mount(t, { altitudeM: 3000, tick: 0 });
  await nextTick();
  assert.equal(Boolean($('.altitude-graph__foot')), true);
});
