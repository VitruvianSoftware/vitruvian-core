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
import { createPinia } from 'pinia';
import { createApp, h, nextTick } from 'vue';
import { useCockpitStore } from './stores/cockpit.js';
import { useEntityCardStore } from './stores/entityCard.js';
import RadioStations from './views/panels/RadioStations.vue';

test('the Cockpit radio list measures from the ridden subject, not the last Context view', async (t) => {
  const station = { id: 'near', name: 'City radio', lat: 30.267, lon: -97.743 };
  const ui = {
    source: 'internet',
    enabled: true,
    presentationActive: true,
    acceptedCatalogGeneration: 1,
    filter: 'all',
    categories: [{ id: 'all', label: 'All' }],
    selected: station,
  };
  const module = {
    getLoadedRadioStations: () => [station],
    stationMatchesRadioCategory: () => true,
    filterRadioStations: (stations) => stations,
  };
  const host = document.body.appendChild(document.createElement('div'));
  const pinia = createPinia();
  const app = createApp({
    render: () => h(RadioStations, { module, ui, cockpit: true }),
  }).use(pinia);
  t.after(() => {
    app.unmount();
    host.remove();
  });
  app.mount(host);
  // The Context view was last left over the station.
  useEntityCardStore(pinia).setView({
    center: { lat: 30.267, lon: -97.743 },
    heightM: 20_000,
  });
  await nextTick();
  const shown = () =>
    host.querySelector('.radio-stations__meta-distance')?.textContent ?? '';
  assert.equal(shown(), '', 'no distance without the subject position');
  useCockpitStore(pinia).publishOrbital({
    name: 'ISS',
    latitude: 30.267 + 9,
    longitude: -97.743,
  });
  await nextTick();
  assert.match(shown(), /^1,00\d km$/);
});
