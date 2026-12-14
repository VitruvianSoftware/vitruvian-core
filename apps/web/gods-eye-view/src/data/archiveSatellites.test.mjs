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
import {
  ARCHIVE_SATELLITE_IDS,
  archiveSatellite,
  archiveSatelliteByNorad,
} from './archiveSatellites.js';

test('a platform name means an archive satellite however the archive spells it', () => {
  assert.equal(archiveSatellite('sentinel-2b'), 'S2B');
  assert.equal(archiveSatellite('Sentinel-2A'), 'S2A');
  assert.equal(archiveSatellite('LANDSAT-9'), 'L9');
  assert.equal(archiveSatellite('Landsat 8'), 'L8');
  assert.equal(archiveSatellite('NOAA-21'), 'N21');
  assert.equal(archiveSatellite('NOAA-20'), null);
  assert.equal(archiveSatellite(undefined), null);
});

test('a NORAD number means an archive satellite, as a string too', () => {
  assert.equal(archiveSatelliteByNorad(42063), 'S2B');
  assert.equal(archiveSatelliteByNorad('49260'), 'L9');
  assert.equal(archiveSatelliteByNorad(54234), 'N21');
  assert.equal(archiveSatelliteByNorad(25544), null);
  assert.equal(archiveSatelliteByNorad(null), null);
  assert.deepEqual(ARCHIVE_SATELLITE_IDS, [
    'S2A',
    'S2B',
    'S2C',
    'L8',
    'L9',
    'N21',
  ]);
});
