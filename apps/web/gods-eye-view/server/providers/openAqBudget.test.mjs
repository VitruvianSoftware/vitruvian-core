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
import { createOpenAqBudget } from './openAqBudget.js';
const start = Date.parse('2026-10-24T12:00:00Z');
const response = (headers, status = 200) =>
  new Response('', { status, headers });

test('shared conservative minute and hourly budgets recover when their windows expire', () => {
  let time = start;
  const budget = createOpenAqBudget(() => time);
  for (let minute = 0; minute < 40; minute++) {
    for (let i = 0; i < 45; i++) budget.take();
    assert.throws(
      () => budget.take(),
      (e) => e.status === 429,
    );
    time += 60_000;
  }
  assert.equal(budget.state().retryAt, start + 3600_000);
  assert.throws(
    () => budget.take(),
    (e) => e.status === 429,
  );
  time = start + 3600_000;
  budget.take();
  assert.equal(budget.state().remaining, 44);
});

test('provider remaining/reset headers reserve requests before 429 and resist reordered responses', () => {
  const reset = '60';
  let time = start;
  const budget = createOpenAqBudget(() => time);
  budget.observe(
    response({ 'x-ratelimit-remaining': '1', 'x-ratelimit-reset': reset }),
  );
  budget.take();
  budget.observe(
    response({ 'x-ratelimit-remaining': '3', 'x-ratelimit-reset': reset }),
  );
  assert.equal(budget.state().remaining, 0);
  assert.throws(
    () => budget.take(),
    (e) => e.retryAt === start + 60_000,
  );
  time += 60_000;
  budget.take();
});

test('429 respects numeric and HTTP-date Retry-After, with a bounded default', () => {
  for (const retry of [
    '120',
    new Date(start + 120_000).toUTCString(),
    'invalid',
  ]) {
    let time = start;
    const budget = createOpenAqBudget(() => time);
    budget.observe(response({ 'retry-after': retry }, 429));
    const deadline = start + (retry === 'invalid' ? 60_000 : 120_000);
    assert.equal(budget.state().retryAt, deadline);
    time = deadline - 1;
    assert.throws(
      () => budget.take(),
      (e) => e.status === 429,
    );
    time++;
    budget.take();
  }
});
