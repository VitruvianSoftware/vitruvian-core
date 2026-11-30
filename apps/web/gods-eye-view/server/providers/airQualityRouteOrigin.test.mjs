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
import { openAqProxy } from './openAq.js';

test('cross-site request to OpenAQ is refused before key lookup', async () => {
  let keyReads = 0,
    fetches = 0;
  let handler;
  openAqProxy({
    getKey: () => {
      keyReads++;
      return 'k';
    },
    fetchImpl: async () => {
      fetches++;
      return new Response('{}', { status: 503 });
    },
  }).configureServer({
    middlewares: {
      use(_p, fn) {
        handler = fn;
      },
    },
  });
  let status;
  await handler(
    {
      method: 'GET',
      url: '/',
      headers: {
        host: 'localhost:5173',
        origin: 'https://evil.example',
        'sec-fetch-site': 'cross-site',
      },
    },
    {
      destroyed: false,
      once() {},
      removeListener() {},
      setHeader() {},
      writeHead(s) {
        status = s;
      },
      end() {
        status ??= this.statusCode;
      },
    },
  );
  assert.equal(
    status,
    403,
    `got ${status}, keyReads=${keyReads}, fetches=${fetches}`,
  );
  assert.equal(keyReads, 0);
});
