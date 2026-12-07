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

// A Contact card flight row rides its flight through the store's owner and
// hands focus to the panel toggle.
import '../testSupport/registerDom.mjs';
import test from 'node:test';
import assert from 'node:assert/strict';
import { createPinia } from 'pinia';
import { createApp, nextTick } from 'vue';
import { createContextState } from './cockpitContextState.js';
import { useCockpitStore } from './stores/cockpit.js';
import CockpitContext from './views/panels/CockpitContext.vue';

test('a flight row rides its flight and focuses the panel toggle', async (t) => {
  document.body.replaceChildren();
  const host = document.body.appendChild(document.createElement('div'));
  const pinia = createPinia();
  const app = createApp(CockpitContext).use(pinia);
  app.mount(host);
  t.after(() => app.unmount());
  const store = useCockpitStore(pinia);
  const rides = [];
  let rode = false;
  store.connect({
    rideAirline: (id) => {
      rides.push(id);
      return rode;
    },
  });
  store.publishPresence({ context: true, contextCollapsed: false });
  store.publishContext({
    ...createContextState(),
    state: 'civilian',
    airlines: [{ id: 'abc123', name: 'DAL120', distance: '12 KM' }],
  });
  await nextTick();
  const row = document.querySelector('.cockpit-context-flight');
  const toggle = document.getElementById('cockpit-context-toggle');
  row.focus();
  row.click();
  assert.deepEqual(rides, ['abc123']);
  assert.notEqual(document.activeElement, toggle);
  rode = true;
  row.click();
  assert.deepEqual(rides, ['abc123', 'abc123']);
  assert.equal(document.activeElement, toggle);
});
