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

// A vessel's Nearby row carries a second line: its type, speed when moving,
// and where it is bound, as its map callout reads them.
import '../testSupport/registerDom.mjs';
import test from 'node:test';
import assert from 'node:assert/strict';
import { createPinia } from 'pinia';
import { createApp, h, nextTick } from 'vue';
import NearbyLists from './views/panels/NearbyLists.vue';

function vessel(key, record) {
  return {
    key,
    title: record.name,
    distanceKm: 1.2,
    identity: {
      layerId: 'ais-live-vessels',
      id: key,
      label: record.name,
      record,
    },
  };
}

test('vessel rows show type, speed and destination on a second line', async (t) => {
  const at = document.body.appendChild(document.createElement('div'));
  const lists = [
    {
      layerId: 'ais-live-vessels',
      layerName: 'Vessels',
      icon: 'directions_boat',
      count: 3,
      items: [
        vessel('a', {
          name: 'ECODIAMOND',
          shipType: '84',
          destination: 'PERIOXI',
        }),
        vessel('b', {
          name: 'HOLGER',
          shipType: '70',
          speedKts: 8,
          destination: 'GR JSY',
        }),
        vessel('c', { name: 'NOTHING KNOWN' }),
      ],
    },
  ];
  const app = createApp({ render: () => h(NearbyLists, { lists }) }).use(
    createPinia(),
  );
  app.mount(at);
  t.after(() => {
    app.unmount();
    at.remove();
  });
  await nextTick();
  const notes = [...at.querySelectorAll('li')].map(
    (row) => row.querySelector('.nearby-lists__via')?.textContent ?? null,
  );
  assert.deepEqual(notes, [
    'Tanker · → PERIOXI',
    'Cargo · 8 kt · → GR JSY',
    null,
  ]);
  // The note goes under the name, so a long one cannot squeeze the name.
  assert.deepEqual(
    [...at.querySelectorAll('li')].map((row) =>
      row.classList.contains('nearby-lists__row--note'),
    ),
    [true, true, false],
  );
});
