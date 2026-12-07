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
import { installVoiceWindow } from '../testSupport/voiceRunnerFakes.mjs';
import {
  entries,
  fixture as missionContext,
  settle,
} from '../testSupport/missionContext.mjs';

installVoiceWindow();
const fixture = (t) => missionContext(t, { voice: true });
const $ = (s) => document.querySelector(s);

test('explicit mission roster over an unfollowed place card', async (t) => {
  const { missions, cards, setRoster, runner } = fixture(t);
  missions.setEnabled(true);
  setRoster(entries());
  cards.select(
    placeIdentity({ name: 'Cape', lat: 28.4, lon: -80.6, from: 'spot' }),
  );
  await settle();
  assert.ok($('#entity-card'), 'precondition: place card shown');
  const result = await runner('set_panel_open', {
    panelId: 'space-missions-panel',
    open: true,
  });
  await settle();
  assert.equal(result.ok, true, `tool reports success: ${result.say}`);
  assert.ok($('.nearby-missions'), 'roster visible after a success reply');
});

test('explicit mission roster over a standalone mission card', async (t) => {
  const { missions, layer, setRoster, runner } = fixture(t);
  missions.setEnabled(true);
  setRoster(entries());
  layer.selectMissionAt(0);
  await settle();
  const result = await runner('set_panel_open', {
    panelId: 'space-missions-panel',
    open: true,
  });
  await settle();
  assert.equal(result.ok, true, `tool reports success: ${result.say}`);
  assert.ok($('.nearby-missions'), 'roster visible after a success reply');
});

test('nearby over standalone mission: success reply means Nearby is visible', async (t) => {
  const { missions, layer, setRoster, runner } = fixture(t);
  missions.setEnabled(true);
  setRoster(entries());
  layer.selectMissionAt(0);
  await settle();
  assert.ok(
    $('#space-mission-panel'),
    'precondition: standalone mission shown',
  );
  const result = await runner('set_context_mode', { mode: 'nearby' });
  await settle();
  assert.equal(result.ok, true, 'tool reports success');
  assert.equal(
    Boolean($('#space-mission-panel')),
    false,
    'mission card no longer covers Nearby',
  );
});
