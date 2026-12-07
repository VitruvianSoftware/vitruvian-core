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

import { readFileSync, readdirSync } from 'node:fs';
import { dirname, join, basename } from 'node:path';
import { fileURLToPath } from 'node:url';

/** The layer directory each layer file's code lives in. */
const LAYER_DIRS = {
  'flights.js': 'flights',
  'militaryFlights.js': 'military',
  'aisLiveVessels.js': 'vessels',
  'satellites.js': 'satellites',
  'rocketLaunches.js': 'launches',
  'militaryInstallations.js': 'installations',
  'militaryAwareness.js': 'awareness',
  'traffic.js': 'traffic',
  'bikeshare.js': 'bikeshare',
  'cctv.js': 'cctv',
};

/** Read actual component owners for structural regression assertions. */
export function readLayerSource(file) {
  const path = file instanceof URL ? fileURLToPath(file) : file;
  const layer = Object.hasOwn(LAYER_DIRS, basename(path))
    ? LAYER_DIRS[basename(path)]
    : null;
  if (!layer) return readFileSync(path, 'utf8');
  const directory = join(dirname(path), '../layers', layer);
  // The aircraft layers draw through shared icon and model layers; they are
  // their code too.
  const shared = ['flights.js', 'militaryFlights.js'].includes(basename(path))
    ? ['aircraftIconLayer.js', 'aircraftModelLayer.js'].map((name) =>
        join(dirname(path), name),
      )
    : [];
  return readdirSync(directory)
    .filter((name) => name.endsWith('.js'))
    .sort()
    .map((name) => join(directory, name))
    .concat(shared)
    .map((file) => readFileSync(file, 'utf8'))
    .join('\n');
}
