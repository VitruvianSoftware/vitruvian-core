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

import assert from 'node:assert/strict';
import test from 'node:test';
import { layerOfferable } from './layerOfferable.js';

test('rejects missing, hidden, key-required, unavailable, and auth-failed rows', () => {
  assert.equal(layerOfferable(null), false);
  assert.equal(layerOfferable(undefined), false);
  assert.equal(
    layerOfferable({ id: 'flights', showInTogglePanel: false, stats: {} }),
    false,
  );
  assert.equal(
    layerOfferable({ id: 'flights', stats: { keyRequired: true } }),
    false,
  );
  assert.equal(
    layerOfferable({ id: 'flights', stats: { sourceUnavailable: true } }),
    false,
  );
  assert.equal(
    layerOfferable({
      id: 'flights',
      stats: { transportStatus: 'auth-failed' },
    }),
    false,
  );
  // auth-failed overrides vouched, keyRequired: false, keyConfigured: true, and lastUpdate.
  assert.equal(
    layerOfferable(
      {
        id: 'ais-live-vessels',
        stats: {
          transportStatus: 'auth-failed',
          keyRequired: false,
          keyConfigured: true,
          lastUpdate: 1234,
        },
      },
      { vouched: true },
    ),
    false,
  );
  assert.equal(
    layerOfferable(
      {
        id: 'local-firms',
        stats: {
          transportStatus: 'auth-failed',
          keyRequired: false,
          keyConfigured: true,
          lastUpdate: 1234,
        },
      },
      { vouched: true },
    ),
    false,
  );
});

test('cold AIS and FIRMS require vouching, keyRequired: false, keyConfigured: true, or a prior update', () => {
  for (const id of ['ais-live-vessels', 'local-firms']) {
    // Unvouched cold feed without server key confirmation is rejected.
    assert.equal(
      layerOfferable({ id, stats: {} }),
      false,
      `${id} cold unvouched`,
    );
    assert.equal(layerOfferable({ id }), false, `${id} missing stats`);

    // Explicit host vouch admits cold feed.
    assert.equal(
      layerOfferable({ id, stats: {} }, { vouched: true }),
      true,
      `${id} cold vouched`,
    );

    // Core BYOK: server reporting keyRequired: false or keyConfigured: true auto-vouches cold feed.
    assert.equal(
      layerOfferable({ id, stats: { keyRequired: false } }),
      true,
      `${id} cold keyRequired: false`,
    );
    assert.equal(
      layerOfferable({ id, stats: { keyConfigured: true } }),
      true,
      `${id} cold keyConfigured: true`,
    );

    // Prior successful update admits the feed without vouching.
    assert.equal(
      layerOfferable({ id, stats: { lastUpdate: 1_700_000_000_000 } }),
      true,
      `${id} warm with lastUpdate`,
    );
  }
});

test('non-keyed layers are offerable cold unless explicitly blocked', () => {
  for (const id of [
    'flights',
    'military',
    'earthquakes',
    'weather-radar',
    'transit',
    'traffic',
  ]) {
    assert.equal(
      layerOfferable({ id, stats: {} }),
      true,
      `${id} cold offerable`,
    );
    assert.equal(layerOfferable({ id }), true, `${id} no stats offerable`);
  }
});
