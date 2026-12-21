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
import { createServer } from 'node:http';
import { isLocalHost } from './noNetwork.mjs';

test('a fetch past this machine fails at once and names the address', async () => {
  const started = Date.now();
  await assert.rejects(fetch('https://example.com/'), (error) =>
    /unit tests have no network: example\.com:443/.test(
      String(error.cause?.message ?? error.message),
    ),
  );
  assert.ok(
    Date.now() - started < 2_000,
    'it fails at once, not after a timeout',
  );
});

test('this machine is still reachable', async () => {
  const server = createServer((request, response) => response.end('ok'));
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
  try {
    const response = await fetch(`http://127.0.0.1:${server.address().port}/`);
    assert.equal(await response.text(), 'ok');
  } finally {
    server.close();
  }
});

test('local hosts are this machine, and nothing else is', () => {
  for (const host of ['localhost', '127.0.0.1', '127.1.2.3', '::1', undefined])
    assert.ok(isLocalHost(host), String(host));
  for (const host of ['example.com', '10.0.0.1', '192.168.1.1', '1.1.1.1'])
    assert.ok(!isLocalHost(host), host);
});
