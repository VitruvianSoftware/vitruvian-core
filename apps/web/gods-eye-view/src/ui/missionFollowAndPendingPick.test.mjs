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

import test from 'node:test';
import assert from 'node:assert/strict';
import { placeIdentity } from './placeCard.js';
import {
  entries,
  fixture as missionContext,
  settle,
} from '../testSupport/missionContext.mjs';

// An aircraft and a camera near the pad, with Space Missions on.
function fixture(t, extraModules = {}) {
  const context = missionContext(t, { layers: true, extraModules });
  context.missions.setEnabled(true);
  context.setRoster(entries());
  return context;
}

test('Back to a mission resumes the follow of the card it covered', async (t) => {
  const { cards, missions, layer } = fixture(t);
  await settle();
  assert.ok(cards.select({ layerId: 'flights', id: 'ual1' }));
  cards.follow();
  await settle();
  assert.equal(cards.isFollowing(), true, 'aircraft followed');
  layer.selectMissionAt(0); // roster row over the follow (keepFollow)
  await settle();
  assert.equal(missions.mission?.id, 'mission-a');
  assert.equal(cards.isFollowing(), true, 'still followed under the mission');
  cards.open(
    placeIdentity({ name: 'Pad road', lat: 28.5, lon: -80.6, from: 'spot' }),
    { fromCard: true },
  );
  await settle();
  assert.equal(cards.isFollowing(), false, 'ground item released the follow');
  assert.equal(cards.back(), true);
  await settle();
  assert.equal(missions.mission?.id, 'mission-a');
  assert.equal(cards.card?.layerId, 'flights');
  assert.equal(cards.isFollowing(), true, 'Back resumes the follow it left');
});

test('opening a mission over a camera with a pending map pick cancels the pick', async (t) => {
  const calls = [];
  const { cards, missions } = fixture(t, {
    'alpr-cameras': {
      selectById: (id) => {
        calls.push(['selectById', id]);
        return false;
      },
      cancelPendingSelect: (id) => calls.push(['cancel', id]),
    },
  });
  await settle();
  assert.ok(cards.open({ layerId: 'alpr-cameras', id: 'cam1' }));
  await settle();
  assert.deepEqual(calls, [['selectById', 'cam1']], 'pick pending');
  cards.open(
    { layerId: 'rocket-launches', id: 'mission-a' },
    { fromCard: true },
  );
  await settle();
  assert.equal(missions.mission?.id, 'mission-a');
  assert.equal(
    cards.card?.key?.startsWith('alpr-cameras'),
    true,
    'camera card kept under the mission',
  );
  assert.ok(
    calls.some(([name]) => name === 'cancel'),
    'pending camera pick cancelled when the mission takes over',
  );
});
