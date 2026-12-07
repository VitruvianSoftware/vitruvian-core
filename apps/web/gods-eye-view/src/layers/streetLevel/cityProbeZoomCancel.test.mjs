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
import { cityMarkerScene } from '../../testSupport/cityMarkerScene.mjs';

const ROWS = Array.from({ length: 40 }, (_, i) => [
  `City${i}`,
  -40 + i * 2,
  -100 + i * 5,
  5_000_000 - i * 1000,
  `C${i}`,
  `Q${1000 + i}`,
]);
const flush = async () => {
  for (let i = 0; i < 20; i++) await Promise.resolve();
};

test('zooming to street level cancels background city probes', async (t) => {
  const calls = [];
  const probe = (city, { signal }) => {
    let release;
    const promise = new Promise((resolve, reject) => {
      release = resolve;
      signal?.addEventListener('abort', () => reject(signal.reason), {
        once: true,
      });
    });
    calls.push({ city: city.name, signal, release });
    return promise;
  };
  const { markers, camera } = cityMarkerScene(t, {
    rows: ROWS,
    providers: [
      {
        on: true,
        def: { id: 'panoramax' },
        instance: { hasImageryNear: probe },
      },
    ],
    flyTo: () => {},
  });
  await flush();
  assert.equal(calls.length, 3);
  camera.height = 500; // street level
  markers.update();
  const atZoom = calls.length;
  for (const call of calls.slice()) call.release(false);
  await flush();
  assert.equal(
    calls[0].signal.aborted,
    true,
    'pending probes aborted on zoom-in',
  );
  assert.equal(
    calls.length,
    atZoom,
    `no new city probe while zoomed in (got ${calls.length - atZoom} more)`,
  );
});
