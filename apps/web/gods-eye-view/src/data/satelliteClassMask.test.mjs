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

import {
  decodeSatelliteClassMask,
  normalizeSatelliteClassMask,
} from './satelliteClassMask.js';

const ALL = Object.freeze({
  stations: true,
  imaging: true,
  nav: true,
  telecom: true,
  probes: true,
  debris: true,
  classified: true,
});
const NONE = Object.freeze(
  Object.fromEntries(Object.keys(ALL).map((id) => [id, false])),
);

test('letters written before the classified class show it where they show imaging', () => {
  assert.equal(decodeSatelliteClassMask('sitpd').classified, true);
  assert.equal(decodeSatelliteClassMask('sintpd').classified, true);
  assert.equal(decodeSatelliteClassMask('tp').classified, false);
  assert.equal(decodeSatelliteClassMask('0').classified, false);
});

test('a class choice keeps its letters unless classified parts from imaging', () => {
  assert.equal(normalizeSatelliteClassMask(ALL), 'sintpd');
  assert.equal(normalizeSatelliteClassMask({ debris: false }), 'sintp');
  assert.equal(normalizeSatelliteClassMask(NONE), '0');
  assert.equal(normalizeSatelliteClassMask({ ...NONE, nav: true }), 'n');
  assert.equal(
    normalizeSatelliteClassMask({ ...ALL, classified: false }),
    'sintpdx',
  );
  assert.equal(
    normalizeSatelliteClassMask({ ...ALL, imaging: false }),
    'sntpdc',
  );
  assert.equal(normalizeSatelliteClassMask({ ...NONE, classified: true }), 'c');
});

test('every class choice comes back from its letters', () => {
  const ids = Object.keys(ALL);
  for (let bits = 0; bits < 1 << ids.length; bits += 1) {
    const choice = Object.fromEntries(
      ids.map((id, index) => [id, Boolean(bits & (1 << index))]),
    );
    const mask = normalizeSatelliteClassMask(choice);
    assert.deepEqual(decodeSatelliteClassMask(mask), choice, mask);
  }
});

test('letters out of order or unknown are refused', () => {
  // `c` with imaging and `x` without it say nothing the letters do not.
  for (const mask of [
    '',
    'ds',
    'ns',
    'tn',
    'sintpdq',
    'cx',
    'xs',
    'sintpdc',
    'ic',
    'x',
    'tx',
  ])
    assert.equal(decodeSatelliteClassMask(mask), null, mask);
});
