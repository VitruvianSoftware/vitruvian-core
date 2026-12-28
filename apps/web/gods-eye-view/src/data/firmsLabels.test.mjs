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
import { readFileSync } from 'node:fs';
import {
  accentForSeverity,
  satelliteShortName,
  formatFrpMw,
} from './firmsLabels.js';

test('FIRMS card accents are the six FRP ramp stops, weakest as the fallback', () => {
  // Ember #9e2a1b … white-hot #fff3b0, lightness rising with power.
  assert.equal(accentForSeverity('ember'), '158, 42, 27');
  assert.equal(accentForSeverity('red'), '210, 64, 31');
  assert.equal(accentForSeverity('flame'), '240, 106, 40');
  assert.equal(accentForSeverity('orange'), '251, 154, 46');
  assert.equal(accentForSeverity('gold'), '253, 200, 74');
  assert.equal(accentForSeverity('white-hot'), '255, 243, 176');
  assert.equal(accentForSeverity('blue'), accentForSeverity('ember'));
  assert.equal(accentForSeverity('chartreuse'), accentForSeverity('ember'));
});

test('FIRMS power that rounds to 10 MW drops the decimal', () => {
  assert.equal(formatFrpMw(9.96), '10');
  assert.equal(formatFrpMw(9.94), '9.9');
  assert.equal(formatFrpMw(0.8), '0.8');
  assert.equal(formatFrpMw(1520.27), '1520');
  assert.equal(formatFrpMw(210.4), '210');
});

test('FIRMS satellite names retain the three VIIRS abbreviations', () => {
  assert.equal(satelliteShortName('N20'), 'N20');
  assert.equal(satelliteShortName('N21'), 'N21');
  assert.equal(satelliteShortName('N'), 'SNPP');
  assert.equal(satelliteShortName('TERRA-X9'), 'TERRA-');
  assert.equal(satelliteShortName(''), '');
});

test('FIRMS helper module cannot resurrect a dedicated canvas renderer', () => {
  const source = readFileSync(new URL('./firmsLabels.js', import.meta.url), 'utf8');
  assert.doesNotMatch(source, /createElement\(['"]canvas['"]\)/);
  assert.doesNotMatch(source, /postRender/);
  assert.doesNotMatch(source, /worldToWindowCoordinates/);
});

test('FIRMS power is written as its one-decimal rounding says, at every value near 10 MW', () => {
  // The rule written out: one decimal, none once that rounds to 10 or more.
  const byText = (frp) =>
    Number(frp).toFixed(Number(Number(frp).toFixed(1)) >= 10 ? 0 : 1);
  const values = [
    0,
    -0,
    -3.25,
    9.84,
    9.85,
    9.9,
    9.94,
    9.949999,
    9.95,
    9.950001,
    9.96,
    9.99,
    10,
    10.05,
    99.95,
    1234.5,
    NaN,
    Infinity,
    -Infinity,
    '9.95',
    '12',
  ];
  for (let x = 9.8; x < 10.1; x += 0.0001) values.push(x);
  for (let i = 0; i < 20000; i++) values.push(Math.random() * 3000);
  for (const frp of values)
    assert.equal(formatFrpMw(frp), byText(frp), String(frp));
});

test('FIRMS satellite names are the same asked again, and for any value', () => {
  for (const raw of [
    'N',
    ' npp ',
    'NOAA-21',
    'n20',
    'Terra',
    'Aqua-Long-Name',
    '',
    undefined,
    null,
    7,
  ]) {
    const first = satelliteShortName(raw);
    assert.equal(satelliteShortName(raw), first);
  }
  assert.equal(satelliteShortName(' npp '), 'SNPP');
  assert.equal(satelliteShortName('Aqua-Long-Name'), 'AQUA-L');
  assert.equal(satelliteShortName(7), '7');
  assert.equal(satelliteShortName(null), '');
});
