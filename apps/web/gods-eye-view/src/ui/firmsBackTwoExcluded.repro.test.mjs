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
import { useEntityCardStore } from './stores/entityCard.js';

// Two detections outside the FIRMS filter, opened one from the other the way
// FilteredOut.open does (revealFire first, then store.open with fromCard).
test('Back from one excluded detection to another draws the first past the filter again', () => {
  const store = useEntityCardStore(createPinia());
  let revealed = null;
  const module = {
    revealFire: (next) => ((revealed = next || null), true),
    revealedFireKey: () => revealed,
    getContextRecord: (id) =>
      revealed === id
        ? {
            id,
            key: id,
            frp: 42,
            acquiredAt: Date.now() - 3_600_000,
            lat: 30.27,
            lon: -97.74,
          }
        : null,
  };
  const row = { id: 'local-firms', name: 'Fires', enabled: true, module };
  store.connect({
    dataManager: () => ({
      layers: new Map([['local-firms', row]]),
      isEnabled: (id) => id === 'local-firms',
      getAll: () => [row],
      subscribe: () => () => {},
    }),
    regionalBrief: async () => null,
    previews: () => null,
    canFollow: () => false,
    follow() {},
    flyTo() {},
  });
  try {
    module.revealFire('fire-a');
    assert.equal(store.open({ layerId: 'local-firms', id: 'fire-a' }), true);
    // FilteredOut.open on card A: reveal B, then open B from the card.
    module.revealFire('fire-b');
    assert.equal(
      store.open(
        { layerId: 'local-firms', id: 'fire-b' },
        { fromCard: true, viaKey: 'filtered:fire-b' },
      ),
      true,
    );
    assert.equal(store.back(), true);
    assert.equal(
      module.revealedFireKey(),
      'fire-a',
      'A is drawn past the filter again',
    );
    assert.equal(store.card.identity.id, 'fire-a');
    assert.equal(store.lost, false, 'A opens live, not as a last-known card');
  } finally {
    store.connect(null);
  }
});
