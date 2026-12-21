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
import { configureApplicationServices } from '../services/application.js';
import { createApplicationRequestServices } from '../services/requests.js';
import { fetchRegionalBrief } from './regionalBrief.js';

test("StyleManager's default regional adapter passes the page language on as lang", async (t) => {
  const urls = [];
  const service = createApplicationRequestServices({
    endpoints: { regional: '/custom/region' },
    fetchImpl: async (url) => {
      urls.push(String(url));
      return new Response(JSON.stringify({ status: 'ready' }), { headers: { 'content-type': 'application/json' } });
    },
  });
  const seen = [];
  const release = configureApplicationServices({
    regional: { getBrief: (lat, lon, options) => { seen.push(options); return service.regional.getBrief(lat, lon, options); } },
  });
  t.after(release);
  const signal = new AbortController().signal;
  await fetchRegionalBrief(30, -97, { signal, language: 'sv' });
  assert.equal(seen[0].signal, signal);
  assert.equal(seen[0].language, 'sv');
  assert.match(urls[0], /&lang=sv$/);
});
