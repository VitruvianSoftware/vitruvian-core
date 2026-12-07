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
import { assertSameNode } from '../testSupport/domAssert.mjs';
import { createPinia } from 'pinia';
import { createApp, nextTick } from 'vue';
import ContextView from './views/ContextView.vue';
import { useEntityCardStore } from './stores/entityCard.js';
import { usePanelChromeStore } from './stores/panelChrome.js';
import { contextSearchOpen, contextSearchText } from './contextSearch.js';

// Context with the record's card open; `gone()` drops it from its feed.
async function shownCard(t, layerId, record) {
  t.mock.method(
    globalThis,
    'fetch',
    async () => new Response('', { status: 503 }),
  );
  document.body.replaceChildren();
  let present = true;
  let notify;
  const row = {
    id: layerId,
    name: layerId,
    enabled: true,
    module: {
      getAnalystRecords: () => (present ? [record] : []),
      getContextRecord: (id) => (present && record.id === id ? record : null),
    },
  };
  const manager = {
    layers: new Map([[layerId, row]]),
    isEnabled: () => true,
    getAll: () => [row],
    subscribe(listener) {
      notify = listener;
      return () => {};
    },
  };
  const pinia = createPinia();
  const app = createApp(ContextView).use(pinia);
  const store = useEntityCardStore(pinia);
  const chrome = usePanelChromeStore(pinia);
  const owner = chrome.connect({});
  t.after(() => {
    store.connect(null);
    chrome.detach(owner);
    app.unmount();
  });
  app.mount(document.body.appendChild(document.createElement('div')));
  chrome.publish(owner, 'global-context-panel', { collapsed: false });
  store.connect({ dataManager: () => manager });
  store.publishInspectorRows([row]);
  store.select({ layerId, id: record.id }, { fly: false });
  await nextTick();
  assert.ok(document.querySelector('#entity-card .quake-summary__mag'));
  return {
    async gone() {
      present = false;
      notify({ type: 'data' });
      store.pulseInspector();
      await nextTick();
    },
  };
}

async function retainedCard(t, layerId, record) {
  await (await shownCard(t, layerId, record)).gone();
  return document.querySelector('#entity-card');
}

test('retained quake card keeps magnitude and depth', async (t) => {
  const card = await retainedCard(t, 'earthquakes', {
    id: 'q1',
    title: 'Quake one',
    lat: 30.27,
    lon: -97.74,
    magnitude: 4.7,
    depthKm: 18,
    timeMs: Date.now() - 3_600_000,
  });
  assert.equal(card.querySelector('.quake-summary__mag')?.textContent, '4.7');
  assert.match(card.textContent, /18 km/);
});

test('retained fire card keeps its fire power', async (t) => {
  const card = await retainedCard(t, 'local-firms', {
    id: 'FIRE-00001',
    lat: 30.27,
    lon: -97.74,
    frp: 7.5,
    confidence: 0.9,
  });
  assert.match(
    card.querySelector('.fire-summary .quake-summary__mag')?.textContent ?? '',
    /7\.5\s*MW/,
  );
  assert.match(card.textContent, /90%/);
});

test('the card search finds a quake by its magnitude class and depth band', async (t) => {
  t.after(() => {
    contextSearchOpen.value = false;
    contextSearchText.value = '';
  });
  await shownCard(t, 'earthquakes', {
    id: 'q1',
    title: 'Quake one',
    lat: 30.27,
    lon: -97.74,
    magnitude: 5.4,
    depthKm: 10,
    timeMs: Date.now() - 3_600_000,
    presentation: { severity: 'Moderate', depthBand: 'Shallow' },
  });
  contextSearchOpen.value = true;
  for (const word of ['Shallow', 'Moderate']) {
    contextSearchText.value = word;
    await nextTick();
    assertSameNode(
      document.querySelector('#entity-card .entity-card__no-match'),
      null,
      word,
    );
    assert.match(
      document.querySelector('#entity-card .entity-card__more')?.textContent ??
        '',
      new RegExp(word),
    );
  }
});
