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
import test, { afterEach } from 'node:test';
import { DataLayerManager } from '../testSupport/dataLayerManager.mjs';
import { bindFakeCesiumCamera } from '../testSupport/fakeCameraPort.mjs';
import {
  fakeVoiceViewer,
  installVoiceWindow,
} from '../testSupport/voiceRunnerFakes.mjs';
import { validateValue } from '../tools/schema.js';
import { GEV_REALTIME_TOOLS } from '../../server/providers/openai/tools.js';
import { createGevActionRunner } from './gevActions.js';
import { planStepLabel } from './speech.js';

installVoiceWindow();
const LAYERS = ['flights', 'radio', 'earthquakes', 'satellites'];
const ACTION = 'set_layer_visibility';
const OFF = { layerId: 'all', enabled: false };

const managers = [];
// A layer left on keeps its timers, which would hold the process open.
afterEach(async () => {
  for (const manager of managers.splice(0)) await manager.destroyAll();
});

async function fixture({ stuck = [], enabled = LAYERS, clear } = {}) {
  const dataManager = new DataLayerManager({});
  managers.push(dataManager);
  for (const id of LAYERS)
    dataManager.register({
      id,
      name: id.toUpperCase(),
      updateInterval: -1,
      async init() {},
      async enable() {},
      async disable() {
        if (stuck.includes(id)) throw new Error('stuck');
      },
      async update() {},
    });
  const viewer = fakeVoiceViewer();
  bindFakeCesiumCamera(viewer);
  const styleManager = {
    clearSelectedLayers:
      clear ?? (() => dataManager.clearSelectedLayers({ origin: 'user' })),
  };
  const run = createGevActionRunner({ viewer, styleManager, dataManager });
  for (const layerId of enabled) await run(ACTION, { layerId, enabled: true });
  const on = () => LAYERS.filter((id) => dataManager.isEnabled(id));
  return { run, on };
}
const ids = (rows) => rows.map((row) => row.layerId).sort();

test('"all" turns every layer off in one call', async () => {
  const { run, on } = await fixture();
  assert.equal(on().length, 4);
  const result = await run(ACTION, OFF);
  assert.equal(result.ok, true);
  assert.deepEqual(ids(result.changed), [...LAYERS].sort());
  assert.deepEqual(on(), []);
  assert.equal(result.say, 'Turned off 4 layers.');
  assert.equal((await run(ACTION, OFF)).say, 'No layers were on.');
});

test('a layer that stayed on is named, and the answer is not a success', async () => {
  const { run } = await fixture({
    stuck: ['radio'],
    enabled: ['flights', 'radio'],
  });
  const result = await run(ACTION, OFF);
  assert.equal(result.ok, false);
  assert.deepEqual(ids(result.changed), ['flights']);
  assert.deepEqual(ids(result.failed), ['radio']);
  assert.equal(result.say, "Turned off FLIGHTS. Couldn't turn off RADIO.");
  assert.equal(result.display.lines.length, 1);
});

test('a clear that failed whole says so without a made-up layer name', async () => {
  const { run } = await fixture({
    clear: async () => ({
      items: [],
      clearedIds: [],
      error: new Error('broken'),
    }),
  });
  const result = await run(ACTION, OFF);
  assert.equal(result.ok, false);
  assert.equal(result.error, 'broken');
  assert.equal(result.say, "Couldn't turn the layers off.");
});

test('"turn everything on" is refused in words meant for the person', async () => {
  const { run, on } = await fixture({ enabled: [] });
  const result = await run(ACTION, { layerId: 'all', enabled: true });
  assert.equal(result.ok, false);
  assert.match(result.say, /only turn everything off/);
  assert.doesNotMatch(JSON.stringify(result.display), /"all"|layerId|"Layer"/);
  assert.deepEqual(on(), []);
});

test('a call from an older turn clears nothing', async () => {
  const { run, on } = await fixture({ enabled: ['flights'] });
  const result = await run(ACTION, OFF, { isCurrent: () => false });
  assert.equal(result.cancelled, true);
  assert.deepEqual(on(), ['flights']);
});

test('the tool offers "all", and the plan step names the command', () => {
  const { parameters } = GEV_REALTIME_TOOLS.find(({ name }) => name === ACTION);
  assert.deepEqual(validateValue(parameters, OFF), []);
  assert.equal(planStepLabel(ACTION, OFF), 'Clear all layers');
});
