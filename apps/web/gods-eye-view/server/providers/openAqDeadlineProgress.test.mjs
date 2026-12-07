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
import { createOpenAqAcquisition } from './openAq.js';
import { start, loc, latestRow, fake } from './openAq.fixture.mjs';

test('viewport deadline partial: the acquisition deadline returns completed stations', async () => {
  const realTimeout = AbortSignal.timeout;
  const deadline = new AbortController();
  AbortSignal.timeout = () => deadline.signal;
  try {
    const { fetchImpl } = fake({
      clock: () => start,
      stations: () => [loc(1, 20, 0, start), loc(2, 20.5, 0, start)],
      latest: (id, { signal }) =>
        id === 1
          ? Response.json({ results: [latestRow(1, start)] })
          : new Promise((_, reject) => {
              signal.addEventListener('abort', () => reject(signal.reason), {
                once: true,
              });
              setTimeout(
                () =>
                  deadline.abort(new DOMException('deadline', 'TimeoutError')),
                20,
              );
            }),
    });
    const source = createOpenAqAcquisition({
      getKey: () => 'fixture',
      now: () => start,
      fetchImpl,
    });
    let error = null,
      snap = null;
    try {
      snap = await source.getSnapshot({ view: [10, -10, 30, 10, 20, 0] });
    } catch (e) {
      error = e;
    }
    assert.equal(
      error,
      null,
      `rejected: ${error?.name} status=${error?.status}`,
    );
    assert.equal(snap.readings.length, 1);
    assert.equal(snap.partial, true);
  } finally {
    AbortSignal.timeout = realTimeout;
  }
});
