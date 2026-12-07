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
import { effectScope, nextTick, reactive } from 'vue';
import { useCardWeather } from './useCardWeather.js';

test('a stationary card renews weather and recovers after its provider stalls', async (t) => {
  t.mock.timers.enable({ apis: ['Date', 'setTimeout'], now: 1000 });
  let calls = 0;
  const store = reactive({
    tick: 0,
    readWeather() {
      calls++;
      return calls === 2
        ? new Promise(() => {})
        : Promise.resolve({ weather: { temperatureC: calls } });
    },
  });
  const scope = effectScope();
  t.after(() => scope.stop());
  const state = scope.run(() =>
    useCardWeather(() => ({ lat: 1, lon: 2 }), store),
  );
  async function advance(ms) {
    t.mock.timers.tick(ms);
    store.tick++;
    await nextTick();
    await new Promise((resolve) => setImmediate(resolve));
  }
  await advance(0);
  assert.equal(state.weather.value.temperatureC, 1);
  await advance(299999);
  assert.equal(calls, 1);
  await advance(1);
  assert.equal(calls, 2);
  await advance(15000);
  assert.equal(state.weather.value, null);
  await advance(60000);
  assert.equal(state.weather.value.temperatureC, 3);
});
