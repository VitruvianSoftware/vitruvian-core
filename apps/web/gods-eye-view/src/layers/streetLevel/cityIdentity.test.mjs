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
import { COVERAGE_RETRY_MS } from './cityMarkers.js';
import { cityMarkerScene } from '../../testSupport/cityMarkerScene.mjs';

import { until } from '../../testSupport/until.mjs';

test('a saved Paris row id does not fly to Lyon after the coverage changes', async (t) => {
  const clock = { now: 1_000_000 };
  t.mock.method(Date, 'now', () => clock.now);
  let asks = 0;
  const { markers, state, flights } = cityMarkerScene(t, {
    providers: [
      {
        on: true,
        def: { id: 'mapillary' },
        instance: {
          overview: async () => {
            asks++;
            if (asks === 1) throw new Error('offline');
            return { configured: true, cells: [[4.84, 45.76, 3]] };
          },
        },
      },
      {
        on: true,
        def: { id: 'kartaview' },
        instance: {
          hasImageryNear: async (city) => city.name === 'Paris',
        },
      },
    ],
  });
  // Each coverage read ends with state.notify: Mapillary's and KartaView's.
  let reads = 0;
  state.notify = () => {
    reads += 1;
  };
  await until(() => reads === 2);
  const [paris] = markers.cities();
  assert.equal(paris.name, 'Paris');
  const countBefore = markers.shownCount();
  state.providers.get('kartaview').on = false;
  clock.now += COVERAGE_RETRY_MS;
  markers.update();
  await until(() => reads === 3);
  assert.equal(markers.cities()[0].name, 'Lyon');
  assert.equal(
    markers.shownCount(),
    countBefore,
    'same count: a count-based revision does not change',
  );
  markers.handlePick(paris.id);
  assert.ok(
    !flights.some((target) => Math.abs(target.lat - 45.764) < 0.01),
    `the stale Paris row (${paris.id}) must not fly to Lyon`,
  );
});
