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
import { parseTrustedProxyIps, isTrustedProxyPeer, sameSiteGated } from './same-site.js';

// isIP() accepts this zoned mixed-notation IPv6 entry, but BlockList.addAddress throws on it.
const ZONED_MIXED = 'fe80:0000:0000:0000:0000:0000:192.168.1.2%eth0';

test('a zoned IPv6 entry is skipped without dropping its neighbours', () => {
  let list;
  assert.doesNotThrow(() => {
    list = parseTrustedProxyIps(`127.0.0.1 ${ZONED_MIXED} 10.0.0.5`);
  });
  assert.equal(isTrustedProxyPeer('127.0.0.1', list), true);
  assert.equal(isTrustedProxyPeer('10.0.0.5', list), true);
  assert.equal(isTrustedProxyPeer('10.0.0.6', list), false);
});

test('a zoned exact IPv6 entry grants no trust (BlockList ignores the zone)', () => {
  const list = parseTrustedProxyIps('fe80::1%eth0 127.0.0.1');
  assert.equal(isTrustedProxyPeer('fe80::1', list), false);
  assert.equal(isTrustedProxyPeer('127.0.0.1', list), true);
});

test('such an entry does not break direct requests to gated routes', () => {
  const previous = process.env.GEV_TRUSTED_PROXY_IPS;
  process.env.GEV_TRUSTED_PROXY_IPS = `127.0.0.1,${ZONED_MIXED}`;
  try {
    let reached = 0;
    const handler = sameSiteGated(() => { reached += 1; });
    const req = { method: 'GET', url: '/', headers: { host: '192.168.1.10:4173' }, socket: { remoteAddress: '192.168.1.20' } };
    const res = { statusCode: 200, setHeader() {}, end() {} };
    for (let i = 0; i < 2; i += 1) assert.doesNotThrow(() => handler(req, res));
    assert.equal(reached, 2);
  } finally {
    if (previous === undefined) delete process.env.GEV_TRUSTED_PROXY_IPS;
    else process.env.GEV_TRUSTED_PROXY_IPS = previous;
  }
});
