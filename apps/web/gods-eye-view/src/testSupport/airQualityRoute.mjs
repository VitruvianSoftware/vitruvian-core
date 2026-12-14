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

// The app server's OpenAQ route as get_air_quality sees it, for tests.
import { parseOpenAqView } from '../../server/providers/openAq.js';
import { composeCatalog, coreTools } from '../tools/index.js';
import { createToolServices } from '../tools/services.js';

export const json = (status, body) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { 'Content-Type': 'application/json' },
  });

// The app server's OpenAQ route as the tool sees it: the real view parser
// (HTTP 400 on refusal), then a fixed payload.
export function routeFetch(payload) {
  const calls = [];
  const fetchImpl = async (input) => {
    const url = new URL(String(input), 'http://app.test');
    if (url.pathname !== '/api/air-quality/openaq') return json(404, {});
    calls.push(url.search);
    try {
      parseOpenAqView(url.searchParams.get('view'));
    } catch (e) {
      return json(e.status || 400, { error: 'OpenAQ unavailable' });
    }
    return json(200, payload);
  };
  return { calls, fetchImpl };
}

export const catalogFor = (fetchImpl) =>
  composeCatalog({
    tools: coreTools,
    services: createToolServices({ fetchImpl, appUrl: 'http://app.test' }),
  });
