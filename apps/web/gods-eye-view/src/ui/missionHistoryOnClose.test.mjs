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
import { entries, fixture, settle } from '../testSupport/missionContext.mjs';

test('a direct roster visit to B does not inherit Back to A', async (t) => {
  const { missions, cards, layer, setRoster } = fixture(t);
  missions.setEnabled(true);
  setRoster(entries());
  layer.selectMissionAt(0);
  await settle();
  cards.open(
    { layerId: 'rocket-launches', id: 'mission-b' },
    { fromCard: true },
  );
  await settle();
  assert.match(
    document.querySelector('#space-mission-panel [data-missions-back]')
      ?.textContent ?? '',
    /Mission A/,
  );
  document.querySelector('#space-mission-panel [data-missions-close]').click();
  await settle();
  assert.equal(missions.mission, null);
  layer.selectMissionAt(1); // the roster row's own command
  await settle();
  const back = document.querySelector(
    '#space-mission-panel [data-missions-back]',
  );
  assert.equal(
    back?.textContent ?? null,
    null,
    'no Back to A on a direct roster visit',
  );
});

test('closing a hopped mission keeps the underlying card Back', async (t) => {
  const { missions, cards, setRoster } = fixture(t);
  missions.setEnabled(true);
  setRoster(entries());
  cards.select(
    placeIdentity({ name: 'Cape', lat: 28.4, lon: -80.6, from: 'spot' }),
  );
  await settle();
  cards.open(
    placeIdentity({ name: 'Pad road', lat: 28.5, lon: -80.6, from: 'spot' }),
    { fromCard: true },
  );
  await settle();
  const padKey = cards.card.key;
  assert.match(
    document.querySelector('#entity-card .entity-card__back')?.textContent ??
      '',
    /Cape/,
  );
  cards.open(
    { layerId: 'rocket-launches', id: 'mission-a' },
    { fromCard: true },
  );
  await settle();
  assert.equal(missions.mission?.id, 'mission-a');
  cards.open(
    { layerId: 'rocket-launches', id: 'mission-b' },
    { fromCard: true },
  );
  await settle();
  assert.equal(missions.mission?.id, 'mission-b');
  document.querySelector('#space-mission-panel [data-missions-close]').click();
  await settle();
  assert.equal(missions.mission, null);
  assert.equal(cards.card?.key, padKey);
  assert.ok(
    document.querySelector('#entity-card .entity-card__back'),
    'Pad road keeps Back to Cape',
  );
});
