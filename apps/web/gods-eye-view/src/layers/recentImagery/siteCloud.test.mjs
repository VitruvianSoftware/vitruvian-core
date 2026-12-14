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
import { createSiteCloudLoader } from './siteCloud.js';

const BOX = { west: 15.6, south: 48.19, east: 15.64, north: 48.21 };
const day = (key) => ({ key, product: 'S2', granules: [{ id: key }] });
const tick = () => new Promise((resolve) => setImmediate(resolve));

/** A measure stub whose calls the test settles by hand. */
function stub() {
  const calls = [];
  const measure = (candidate, box, { signal }) =>
    new Promise((resolve, reject) => {
      calls.push({ key: candidate.key, box, signal, resolve, reject });
    });
  const settle = (key, result) =>
    calls.find((call) => call.key === key).resolve(result);
  const fail = (key) =>
    calls.find((call) => call.key === key).reject(new Error('HTTP 403'));
  return { calls, measure, settle, fail };
}

test('runs at most two at a time, lower priority number first', async () => {
  const { calls, measure, settle } = stub();
  const loader = createSiteCloudLoader({ measure });
  loader.request(day('a'), BOX, 2);
  loader.request(day('b'), BOX, 2);
  loader.request(day('c'), BOX, 0);
  loader.request(day('d'), BOX, 1);
  assert.deepEqual(
    calls.map((call) => call.key),
    ['a', 'b'],
  );
  settle('a', { cloudPct: 10, snowPct: 0, validPx: 9 });
  await tick();
  assert.deepEqual(
    calls.map((call) => call.key),
    ['a', 'b', 'c'],
  );
  settle('b', { cloudPct: 10, snowPct: 0, validPx: 9 });
  await tick();
  assert.equal(calls.at(-1).key, 'd');
});

test('a measured day reads its figure and is not asked again', async () => {
  const { calls, measure, settle } = stub();
  const loader = createSiteCloudLoader({ measure });
  const seen = [];
  loader.subscribe((key) => seen.push(key));
  loader.request(day('a'), BOX);
  assert.equal(loader.get('a').status, 'loading');
  settle('a', { cloudPct: 31.4, snowPct: 2, validPx: 2500 });
  await tick();
  assert.deepEqual(loader.get('a'), {
    status: 'measured',
    cloudPct: 31.4,
    snowPct: 2,
  });
  assert.deepEqual(seen, ['a']);
  loader.request(day('a'), BOX, 0);
  assert.equal(calls.length, 1);
});

test('a measured day keeps the cloud mask it was counted from', async () => {
  const { measure, settle } = stub();
  const loader = createSiteCloudLoader({ measure });
  loader.request(day('a'), BOX);
  const mask = { cols: 2, rows: 1, cloud: Uint8Array.from([1, 0]) };
  settle('a', { cloudPct: 50, snowPct: 0, validPx: 2, mask });
  await tick();
  assert.equal(loader.get('a').mask, mask);
  loader.reset();
  assert.equal(loader.get('a').mask, undefined);
});

test('reset aborts running measurements and drops their results', async () => {
  const { calls, measure, settle } = stub();
  const loader = createSiteCloudLoader({ measure });
  loader.request(day('a'), BOX);
  loader.reset();
  assert.equal(calls[0].signal.aborted, true);
  settle('a', { cloudPct: 5, snowPct: 0, validPx: 9 });
  await tick();
  assert.equal(loader.get('a').status, 'unknown');
  // The next box's request runs at once: the aborted one holds no slot.
  loader.request(day('b'), BOX);
  loader.request(day('c'), BOX);
  assert.deepEqual(
    calls.map((call) => call.key),
    ['a', 'b', 'c'],
  );
});

test('a failed measurement reads error and is not retried by a repeat request', async () => {
  const { calls, measure, fail } = stub();
  const loader = createSiteCloudLoader({ measure });
  loader.request(day('a'), BOX);
  fail('a');
  await tick();
  assert.equal(loader.get('a').status, 'error');
  assert.equal(loader.get('a').cloudPct, null);
  loader.request(day('a'), BOX);
  assert.equal(calls.length, 1);
});

test('a result with no valid point reads none', async () => {
  const { measure, settle } = stub();
  const loader = createSiteCloudLoader({ measure });
  loader.request(day('a'), BOX);
  settle('a', { cloudPct: null, snowPct: null, validPx: 0 });
  await tick();
  assert.equal(loader.get('a').status, 'none');
});

test('retain drops queued days outside the set', async () => {
  const { calls, measure, settle } = stub();
  const loader = createSiteCloudLoader({ measure, maxInFlight: 1 });
  loader.request(day('a'), BOX);
  loader.request(day('b'), BOX);
  loader.request(day('c'), BOX);
  loader.retain(new Set(['a', 'c']));
  settle('a', { cloudPct: 1, snowPct: 0, validPx: 1 });
  await tick();
  assert.deepEqual(
    calls.map((call) => call.key),
    ['a', 'c'],
  );
  assert.equal(loader.get('b').status, 'unknown');
});

test('a queued day asked again at a lower number moves up', async () => {
  const { calls, measure, settle } = stub();
  const loader = createSiteCloudLoader({ measure, maxInFlight: 1 });
  loader.request(day('a'), BOX, 2);
  loader.request(day('b'), BOX, 2);
  loader.request(day('c'), BOX, 2);
  loader.request(day('c'), BOX, 0);
  settle('a', { cloudPct: 1, snowPct: 0, validPx: 1 });
  await tick();
  assert.equal(calls.at(-1).key, 'c');
});
