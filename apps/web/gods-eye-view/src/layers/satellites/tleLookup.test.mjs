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
import { createOrbits } from './orbits.js';
import { createState } from './state.js';

// A mission payload is matched by name against a whole catalog's parsed
// entries. The layer holds those entries weakly: one roster's lookups share a
// parse, and the catalog's entries are not kept once nothing uses them.

const SXM = `SXM-11
1 69728U 26148A   26208.65166678  .00000015  00000+0  00000+0 0  9990
2 69728   0.0784 264.9826 0001797 240.4588 273.9506  1.00271527   440`;
const OTHER = `SXM-12
1 69729U 26148B   26208.65166678  .00000015  00000+0  00000+0 0  9990
2 69729   0.0784 264.9826 0001797 240.4588 273.9506  1.00271527   440`;

function orbits() {
  const state = createState({ services: { overlays: {} } });
  const { findSatelliteOrbitTrackInTle } = createOrbits({
    state,
    services: {},
    parts: { rendering: { _rendererPositions: (points) => points } },
  });
  return { state, find: findSatelliteOrbitTrackInTle };
}

test('a catalog is parsed once for its lookups, and held weakly', () => {
  const { state, find } = orbits();
  assert.equal(state._lookupTleEntries, null, 'nothing is held at first');
  assert.equal(find(SXM, 'Sirius SXM-11')?.noradId, 69728);
  assert.ok(state._lookupTleEntries instanceof WeakRef);
  const entries = state._lookupTleEntries.deref();
  assert.equal(find(SXM, 'SXM-11')?.noradId, 69728);
  assert.equal(
    state._lookupTleEntries.deref(),
    entries,
    'the same catalog reuses its parse',
  );
  assert.equal(find(OTHER, 'SXM-12')?.noradId, 69729);
  assert.notEqual(state._lookupTleEntries.deref(), entries, 'another catalog');
});

test('entries collected since are parsed again', () => {
  const { state, find } = orbits();
  find(SXM, 'SXM-11');
  // As once the garbage collector has taken the entries.
  state._lookupTleEntries = { deref: () => undefined };
  assert.equal(find(SXM, 'SXM-11')?.noradId, 69728);
  assert.ok(state._lookupTleEntries instanceof WeakRef);
});
