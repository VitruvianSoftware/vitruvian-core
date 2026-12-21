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
import { remapSnapshotIds } from './keepRemap.js';

const snapshot = () => ({
  version: 1,
  shapes: [{ id: 'anno-1' }, { id: 'anno-2' }],
  files: [{ id: 'import-1' }],
  groups: {
    folders: [],
    members: {
      'drawn:anno-1': 'g1',
      'drawn:anno-2': 'g1',
      'import:import-1:3': 'g2',
    },
  },
  runs: [
    {
      resolvedInput: {
        scope: {
          markId: 'anno-1',
          areaId: 'drawn:anno-1',
          resolvedAreaId: 'import:import-1:0',
        },
      },
    },
  ],
});

test('remapSnapshotIds renames drawn and imported ids everywhere', () => {
  const original = snapshot();
  const out = remapSnapshotIds(original, {
    shapes: new Map([['anno-1', 'anno-9']]),
    files: new Map([['import-1', 'import-7']]),
  });
  assert.deepEqual(
    out.shapes.map((s) => s.id),
    ['anno-9', 'anno-2'],
  );
  assert.equal(out.files[0].id, 'import-7');
  assert.deepEqual(out.groups.members, {
    'drawn:anno-9': 'g1',
    'drawn:anno-2': 'g1',
    'import:import-7:3': 'g2',
  });
  const scope = out.runs[0].resolvedInput.scope;
  assert.equal(scope.markId, 'anno-9');
  assert.equal(scope.areaId, 'drawn:anno-9');
  assert.equal(scope.resolvedAreaId, 'import:import-7:0');
  assert.deepEqual(original, snapshot(), 'the input is not changed');
});

test('remapSnapshotIds with nothing to rename changes nothing', () => {
  assert.deepEqual(remapSnapshotIds(snapshot(), {}), snapshot());
});
