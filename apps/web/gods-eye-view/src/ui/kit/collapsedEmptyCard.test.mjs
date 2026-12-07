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

import '../../testSupport/registerDom.mjs';
import test from 'node:test';
import assert from 'node:assert/strict';
import { createApp, h, nextTick, reactive } from 'vue';
import ContextListCard, { resetListCardMemory } from './ContextListCard.vue';

test('a collapsed card whose filtered rows go to zero keeps a way to reopen its filters', async (t) => {
  resetListCardMemory();
  document.body.replaceChildren();
  const host = document.body.appendChild(document.createElement('div'));
  const state = reactive({
    id: 'radio-tmp',
    title: 'Radio',
    collapsible: true,
    items: [{ id: 's1', name: 'One' }],
  });
  const app = createApp({
    render: () =>
      h(
        ContextListCard,
        { ...state },
        {
          row: ({ item }) => h('span', item.name),
          filter: () => h('div', { class: 'filters' }, 'chips'),
          empty: () => h('span', '0 results'),
        },
      ),
  });
  app.mount(host);
  t.after(() => app.unmount());
  await nextTick();
  await nextTick();
  const toggle = () => document.querySelector('.layer-card__toggle');
  assert.ok(toggle(), 'toggle shown with rows');
  toggle().click();
  await nextTick();
  await nextTick();
  assert.equal(document.querySelector('.filters'), null, 'filters fold away');
  state.items = []; // the selected tag/city loses its last station
  await nextTick();
  await nextTick();
  const filters = host.querySelector('.filters');
  assert.ok(filters, 'the empty card exposes its filters');
  filters.dispatchEvent(new Event('pointerdown', { bubbles: true }));
  state.items = [{ id: 's2', name: 'Two' }];
  await nextTick();
  assert.equal(toggle().getAttribute('aria-expanded'), 'true');
  assert.ok(host.querySelector('.filters'));
  assert.match(host.textContent, /Two/);
});
