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

// src/layers/satellites/sgp4Geodetic.test.mjs — satrecs packed for the
// positions worker and unpacked there give the original's fields, in its
// order, and the same SGP4 numbers to the bit.
import test from 'node:test';
import assert from 'node:assert/strict';
import { propagate } from 'satellite.js';
import {
  FIXTURE_AT_MS,
  orbitCatalogFixture,
} from '../../testSupport/orbitCatalogFixture.mjs';
import { geodeticState, packSatrecs, unpackSatrecs } from './sgp4Geodetic.js';

const DAY_MS = 86_400_000;
const satrecsOf = () => orbitCatalogFixture(7).map(([, satrec]) => satrec);

/** A state as the positions worker reads it: none when SGP4 throws. */
function stateAt(satrec, date) {
  try {
    return geodeticState(satrec, date);
  } catch {
    return null;
  }
}

/** Every number a state gives, null and undefined included. */
const numbersOf = (state) =>
  state === null
    ? [null]
    : [
        state.position.x,
        state.position.y,
        state.position.z,
        state.velocity?.x,
        state.velocity?.y,
        state.velocity?.z,
        state.gmst,
        state.latitude,
        state.longitude,
        state.altitude,
        state.speedMps,
      ];

test('an unpacked catalog has the original fields, values and order', () => {
  const originals = satrecsOf();
  const back = unpackSatrecs(structuredClone(packSatrecs(satrecsOf())));
  assert.equal(back.length, originals.length);
  for (let i = 0; i < originals.length; i++) {
    assert.deepEqual(Object.keys(back[i]), Object.keys(originals[i]));
    for (const key of Object.keys(originals[i]))
      assert.ok(Object.is(back[i][key], originals[i][key]), `${i}.${key}`);
  }
});

test('an unpacked catalog propagates to the same numbers, bit for bit', () => {
  const originals = satrecsOf();
  const back = unpackSatrecs(structuredClone(packSatrecs(satrecsOf())));
  // SGP4 writes into a satrec as it goes, so both run the same times in the
  // same order, and their fields are compared again at the end.
  for (const days of [-3, -0.5, 0, 0.25, 1, 7, 30]) {
    const date = new Date(FIXTURE_AT_MS + days * DAY_MS);
    for (let i = 0; i < originals.length; i++) {
      const want = numbersOf(stateAt(originals[i], date));
      const got = numbersOf(stateAt(back[i], date));
      assert.equal(got.length, want.length);
      for (let k = 0; k < want.length; k++)
        assert.ok(Object.is(got[k], want[k]), `${days} d, ${i}, ${k}`);
      const wantRaw = propagate(originals[i], date);
      const gotRaw = propagate(back[i], date);
      assert.deepEqual(gotRaw, wantRaw);
    }
  }
  for (let i = 0; i < originals.length; i++)
    for (const key of Object.keys(originals[i]))
      assert.ok(Object.is(back[i][key], originals[i][key]), `${i}.${key}`);
});
