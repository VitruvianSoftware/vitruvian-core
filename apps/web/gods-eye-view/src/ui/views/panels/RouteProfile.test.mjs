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

// An open route profile labels the plane with its flight level only while
// heights are pressure altitudes, and changes label when that flips.
import '../../../testSupport/registerDom.mjs';
import test from 'node:test';
import assert from 'node:assert/strict';
import { createApp, h, nextTick } from 'vue';
import { createPinia } from 'pinia';
import {
  noteFlightLevelRuleChange,
  setFlightLevelRule,
} from '../../../data/flightLevelRule.js';
import RouteProfile from './RouteProfile.vue';

test('the plane reads in feet while heights are not pressure altitudes', async (t) => {
  let pressure = true;
  setFlightLevelRule(() => pressure);
  document.body.replaceChildren();
  const app = createApp({
    render: () =>
      h(RouteProfile, {
        from: 'SFO',
        to: 'JFK',
        share: 0.5,
        altitudeM: 11_064.24,
      }),
  });
  app.use(createPinia());
  app.mount(document.body.appendChild(document.createElement('div')));
  t.after(() => {
    app.unmount();
    setFlightLevelRule(null);
  });
  const text = () => document.body.textContent;
  assert.match(text(), /FL360/);
  pressure = false;
  noteFlightLevelRuleChange();
  await nextTick();
  assert.doesNotMatch(text(), /FL\d/);
  assert.match(text(), /36,300 ft/);
  pressure = true;
  noteFlightLevelRuleChange();
  await nextTick();
  assert.match(text(), /FL360/);
});
