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
import { catalogFor, routeFetch } from '../../testSupport/airQualityRoute.mjs';

test('get_air_quality refuses a zero-width bbox as invalid_arguments before any OpenAQ request', async () => {
  const route = routeFetch({ schemaVersion: 1, readings: [] });
  const catalog = catalogFor(route.fetchImpl);
  for (const bbox of [
    [20, 50, 20, 51],
    [21, 52, 21, 53],
    [180, 50, -180, 51],
  ]) {
    await assert.rejects(
      catalog.call('get_air_quality', { area: { bbox } }),
      (error) =>
        error.code === 'invalid_arguments' && /bbox/.test(error.message),
    );
  }
  assert.equal(route.calls.length, 0);
  // Controls: an antimeridian crossing and a full-longitude box still work.
  for (const bbox of [
    [179, 50, -179, 51],
    [-180, 40, 180, 41],
  ]) {
    const result = await catalog.call('get_air_quality', { area: { bbox } });
    assert.equal(result.data.total, 0);
  }
  assert.equal(route.calls.length, 2);
});
