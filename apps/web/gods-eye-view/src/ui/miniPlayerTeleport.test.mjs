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
import { computed, createApp, h, nextTick, ref, Teleport } from 'vue';
import { stickyTeleportTarget } from './radioContext.js';

// ContextView.vue's mini-player Teleport: Cockpit Radio slot or dock footer,
// disabled while neither shows.
test('the mini player follows the dock after Cockpit Radio closed', async (t) => {
  document.body.innerHTML =
    '<div id="cockpit-radio-mini"></div><div id="context-mini-foot"></div><div id="app"></div>';
  const cockpitRadioOpen = ref(false);
  const docked = ref(false);
  const disabled = computed(() => !cockpitRadioOpen.value && !docked.value);
  const to = stickyTeleportTarget(
    () =>
      cockpitRadioOpen.value ? '#cockpit-radio-mini' : '#context-mini-foot',
    () => disabled.value,
  );
  const app = createApp({
    render: () =>
      h(Teleport, { to: to.value, disabled: disabled.value, defer: true }, [
        h('span', { id: 'player' }),
      ]),
  });
  app.mount('#app');
  t.after(() => app.unmount());
  const parent = () => document.getElementById('player').parentElement.id;
  await nextTick();
  cockpitRadioOpen.value = true;
  await nextTick();
  assert.equal(parent(), 'cockpit-radio-mini');
  cockpitRadioOpen.value = false;
  await nextTick();
  docked.value = true;
  await nextTick();
  assert.equal(parent(), 'context-mini-foot');
  docked.value = false;
  await nextTick();
  cockpitRadioOpen.value = true;
  await nextTick();
  assert.equal(parent(), 'cockpit-radio-mini');
});
