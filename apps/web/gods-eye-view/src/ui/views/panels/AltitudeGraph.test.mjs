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

// An aircraft's altitude reads "On the ground" on the card once it reports
// being on the ground, and its cockpit preview's tape reads 0 ft there, as
// the Cockpit does.
import '../../../testSupport/registerDom.mjs';
import test from 'node:test';
import assert from 'node:assert/strict';
import { createApp, h, nextTick, reactive } from 'vue';
import { createPinia } from 'pinia';
import { formatNumber, t as translate } from '../../../i18n/index.js';
import AltitudeGraph from './AltitudeGraph.vue';
import FlightCockpitView from './FlightCockpitView.vue';

function mount(t, component, initial, pinia = null) {
  document.body.replaceChildren();
  const props = reactive({ ...initial });
  const app = createApp({ render: () => h(component, { ...props }) });
  if (pinia) app.use(pinia);
  app.mount(document.body.appendChild(document.createElement('div')));
  t.after(() => app.unmount());
  return props;
}

test('the altitude reads "On the ground" after touchdown, and figures again after take-off', async (t) => {
  const props = mount(t, AltitudeGraph, {
    altitudeM: 304.8,
    onGround: false,
    tick: 1,
  });
  const now = () =>
    document.querySelector('.altitude-graph__now')?.textContent;
  await nextTick();
  assert.equal(now(), translate('{n} ft', { n: formatNumber(1000) }));
  // The feed keeps the last airborne altitude on the ground.
  Object.assign(props, { altitudeM: 68.58, onGround: true, tick: 2 });
  await nextTick();
  assert.equal(now(), translate('On the ground'));
  // Drawn at 0: the head of the line sits on the baseline.
  const dot = document.querySelector('.altitude-graph__head-dot');
  assert.equal(parseFloat(dot.style.top) > 90, true, dot.style.top);
  Object.assign(props, { altitudeM: 609.6, onGround: false, tick: 3 });
  await nextTick();
  assert.equal(now(), translate('{n} ft', { n: formatNumber(2000) }));
});

test("the card's cockpit preview tape reads 0 ft on the ground", async (t) => {
  const props = mount(
    t,
    FlightCockpitView,
    {
      lat: 13.69,
      lon: 100.75,
      altitudeM: 68.58,
      onGround: false,
      heading: 190,
      active: true,
    },
    createPinia(),
  );
  const tape = () =>
    document.querySelector('.flight-cockpit__tape--alt b')?.textContent;
  await nextTick();
  assert.equal(tape(), formatNumber(225));
  props.onGround = true;
  await nextTick();
  assert.equal(tape(), formatNumber(0));
});
