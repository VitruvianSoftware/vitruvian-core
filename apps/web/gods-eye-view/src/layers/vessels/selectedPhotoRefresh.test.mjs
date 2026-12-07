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
import { VesselRecords } from './records.js';
import { createVesselSnapshotRenderer } from './snapshotRenderer.js';

test('the selected vessel is looked up again when a refresh brings its IMO', () => {
  const records = new VesselRecords();
  const state = { records, selectedRecord: null };
  const asked = [];
  const renderer = createVesselSnapshotRenderer({
    state,
    rendering: {
      ensureCollections() {},
      makeOccluder: () => null,
      renderRowLimit: () => Infinity,
      prepareRecordVisual() {},
      addRecordPrimitives() {},
      syncRecordIcon() {},
      updateVisibility() {},
    },
    selection: { registerSelectedContext() {} },
    cards: { updateSelectedVesselHud() {} },
    photos: { requestVesselPhoto: (record) => asked.push(record.imo) },
    followsClock: () => false,
  });
  const row = { id: 'a', mmsi: '310627000', lat: 51.9, lon: 4.05 };
  renderer.reconcileVessels({}, [row]);
  state.selectedRecord = records.byId.get('a');
  renderer.reconcileVessels({}, [{ ...row, imo: '9241061' }]);
  assert.deepEqual(asked, ['9241061']);
});
