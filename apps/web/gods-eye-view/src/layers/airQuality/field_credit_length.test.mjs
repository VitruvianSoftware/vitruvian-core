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

// A host's credit is shown as written, or the
// manifest is refused; it is never silently cut.
import assert from 'node:assert/strict';
import test from 'node:test';
import { readFieldManifest } from './field.js';

test('a credit longer than 500 characters is kept whole or refused', () => {
  const credit =
    'Contains modified Copernicus Atmosphere Monitoring Service information 2026. '.repeat(
      6,
    ) + 'Second provider: required wording ends HERE.';
  assert.ok(credit.length > 500);
  let manifest = null;
  try {
    manifest = readFieldManifest({
      run: '2026-11-20T00:00:00Z',
      credit,
      scale: { pm25: 1, pm10: 1, o3: 1, no2: 1, so2: 1, co: 1, aqi: 1 },
      global: { width: 2, height: 2, lon0: 0, lat0: 0, step: 1, steps: [0] },
    });
  } catch {
    return; // refused explicitly: acceptable
  }
  assert.equal(manifest.credit, credit);
});
