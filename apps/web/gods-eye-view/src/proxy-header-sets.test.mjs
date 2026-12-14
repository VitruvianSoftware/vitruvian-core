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
import { readFileSync } from 'node:fs';
import { admitSameSiteRequest } from './localRequestGate.mjs';

const base = { hostHeader: 'gev.example.com', protocol: 'https:', origin: 'https://gev.example.com', secFetchSite: 'same-origin', isTrustedProxy: true };
// Caddy 2.10+ reverse_proxy adds Via unconditionally and sets X-Forwarded-For/-Proto/-Host.
const caddyDefault = { via: '1.1 Caddy', 'x-forwarded-for': '203.0.113.9', 'x-forwarded-proto': 'https', 'x-forwarded-host': 'gev.example.com' };
// Values for the headers a recipe sets; any other header gets a placeholder the gate still sees.
const forwarded = { 'x-forwarded-for': '203.0.113.9', 'x-forwarded-proto': 'https' };

/** The one paragraph of `file` that gives the trusted-proxy recipes. */
function recipe(file) {
  const text = readFileSync(new URL(`../${file}`, import.meta.url), 'utf8');
  const paragraphs = text.split('\n').filter((line) => line.includes('GEV_TRUSTED_PROXY_IPS') && line.includes('header_up -'));
  assert.equal(paragraphs.length, 1, `${file} has one trusted-proxy recipe paragraph`);
  return paragraphs[0];
}

for (const file of ['README.md', 'SECURITY.md']) {
  test(`the Caddy recipe in ${file} yields a header set the trusted gate admits`, () => {
    const removed = [...recipe(file).matchAll(/header_up -([A-Za-z-]+)/g)].map((m) => m[1].toLowerCase());
    const headers = Object.fromEntries(Object.entries(caddyDefault).filter(([k]) => !removed.includes(k)));
    assert.deepEqual(admitSameSiteRequest({ ...base, proxyHeaders: headers }), { ok: true }, `${file} removes ${removed.join(', ')}`);
  });

  test(`the nginx recipe in ${file} yields a header set the trusted gate admits`, () => {
    const set = [...recipe(file).matchAll(/proxy_set_header ([A-Za-z-]+) /g)].map((m) => m[1].toLowerCase()).filter((name) => name !== 'host');
    assert.ok(set.includes('x-forwarded-proto'), `${file} has an nginx proxy_set_header recipe`);
    const headers = Object.fromEntries(set.map((name) => [name, forwarded[name] ?? 'recipe']));
    assert.deepEqual(admitSameSiteRequest({ ...base, proxyHeaders: headers }), { ok: true }, `${file} sets ${set.join(', ')}`);
  });
}

test('Caddy defaults are refused; without Via and X-Forwarded-Host they are admitted', () => {
  assert.equal(admitSameSiteRequest({ ...base, proxyHeaders: caddyDefault }).ok, false);
  const { via: _via, 'x-forwarded-host': _host, ...rest } = caddyDefault;
  assert.equal(admitSameSiteRequest({ ...base, proxyHeaders: rest }).ok, true);
});

test('a listed proxy may forward a request with neither Origin nor Sec-Fetch-Site', () => {
  assert.equal(admitSameSiteRequest({ hostHeader: 'gev.example.com', protocol: 'https:', isTrustedProxy: true, proxyHeaders: forwarded }).ok, true);
});
