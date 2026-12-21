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
import { layerSnapshot } from '../data/layerSnapshot.js';
import { staleAgeToken } from '../hudTelemetry.js';
import { presentLayerToggle } from './layerPanel.js';
import { inspectorFeedLabel, presentLayerRow } from './layerRowState.js';

const NOW = Date.UTC(2026, 5, 1, 12, 0, 0);
const MINUTE = 60_000;
const HOUR = 60 * MINUTE;

function surfaces(stats) {
  const layer = { id: 'traffic', name: 'Traffic', enabled: true, stats };
  const row = presentLayerRow({ id: 'traffic', stats });
  const snapshot = layerSnapshot(layer, { now: NOW });
  return {
    chip: presentLayerToggle(layer, NOW).text,
    inspector: inspectorFeedLabel(row.tone, row, NOW),
    hud: staleAgeToken(snapshot.ageSec).full,
    ageSec: snapshot.ageSec,
  };
}

test('row chip, inspector, HUD and snapshot agree on tiles loaded now that are 2 h old', () => {
  const shown = surfaces({
    stale: true,
    count: 40,
    source: 'TomTom',
    lastUpdate: NOW,
    oldestTileAt: NOW - 2 * HOUR,
  });
  assert.deepEqual(shown, {
    chip: '2H AGO',
    inspector: 'Updated 2 h ago',
    hud: '2H AGO',
    ageSec: 7200,
  });
});

test('row chip, inspector, HUD and snapshot agree on a layer following the clock 10 min behind its scene time', () => {
  const scene = NOW - 5 * HOUR;
  const shown = surfaces({
    stale: true,
    count: 40,
    source: 'TomTom',
    lastUpdate: scene - 10 * MINUTE,
    atMs: scene,
  });
  assert.deepEqual(shown, {
    chip: '10M AGO',
    inspector: 'Updated 10 min ago',
    hud: '10M AGO',
    ageSec: 600,
  });
});
