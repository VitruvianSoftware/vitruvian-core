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
import { nextTick } from 'vue';
import { focusInCard } from './cardFocus.js';

test('delayed card focus respects later keyboard focus and card navigation', async (t) => {
  const host = document.createElement('div');
  host.innerHTML =
    '<button>Search</button><section id="entity-card"><h2 class="entity-card__title">Airport</h2></section>';
  document.body.append(host);
  t.after(() => host.remove());
  const store = { card: { key: 'airport:A' } };
  const search = host.querySelector('button');
  const title = host.querySelector('h2');
  const pending = focusInCard(['.missing'], store, { turns: 3 });
  await nextTick();
  search.focus();
  assert.equal(await pending, null);
  assert.equal(document.activeElement, search);

  const oldCard = focusInCard(['.missing'], store, { turns: 3 });
  await nextTick();
  store.card = { key: 'airport:B' };
  assert.equal(await oldCard, null);
  assert.equal(document.activeElement, search);

  const immediate = focusInCard([], store);
  await nextTick();
  assert.equal(document.activeElement, title);
  assert.equal(await immediate, title);
});
