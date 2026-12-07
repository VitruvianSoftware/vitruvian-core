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

import { readResponseJsonCapped } from './httpBody.js';

/**
 * Read a same-origin proxy snapshot of rows: the proxy answers from its last
 * snapshot, marked stale, while its upstream is unreachable.
 * @param {typeof fetch} fetchImpl
 * @param {string} path Same-origin proxy path.
 * @param {{upstream: string, malformed: string, signal?: AbortSignal}} options
 *   `upstream` names the service in an HTTP error; `malformed` is the error
 *   for a body without rows.
 * @returns {Promise<{rows: object[], stale: boolean, fetchedAt: number|null}>}
 */
export async function fetchProxyRows(
  fetchImpl,
  path,
  { upstream, malformed, signal } = {},
) {
  signal?.throwIfAborted();
  const response = await fetchImpl(path, { signal });
  if (!response.ok) throw new Error(`${upstream} HTTP ${response.status}`);
  const payload = await readResponseJsonCapped(
    response,
    80 * 1024 * 1024,
    signal,
  );
  signal?.throwIfAborted();
  if (!Array.isArray(payload?.rows)) throw new Error(malformed);
  return {
    rows: payload.rows,
    stale: payload.stale === true,
    fetchedAt: Number.isFinite(payload.fetchedAt) ? payload.fetchedAt : null,
  };
}
