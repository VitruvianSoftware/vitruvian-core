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

/** Bounded per-key and aggregate request admission. */
const RATE_LIMITER_MAX_KEYS = 2000;

export function makeRateLimiter({
  windowMs,
  max,
  globalMax,
  maxKeys = RATE_LIMITER_MAX_KEYS,
  now = () => Date.now(),
}) {
  const hits = new Map(); // key -> number[] (timestamps within window)
  let globalTimes = []; // all hits in window, for the global backstop
  return function allow(key, { charge = true } = {}) {
    const at = now();
    if (globalMax) {
      globalTimes = globalTimes.filter((t) => at - t < windowMs);
      if (globalTimes.length >= globalMax) return false;
    }
    const recent = (hits.get(key) || []).filter((t) => at - t < windowMs);
    if (recent.length >= max) {
      hits.set(key, recent);
      return false;
    }
    if (!charge) return true;
    recent.push(at);
    hits.set(key, recent);
    if (globalMax) globalTimes.push(at);
    if (hits.size > 256) {
      for (const [k, v] of hits) {
        if (!v.length || at - v[v.length - 1] >= windowMs) hits.delete(k);
      }
    }
    // Hard key cap so a key-rotating caller can't grow the map without bound.
    if (hits.size > maxKeys) hits.delete(hits.keys().next().value);
    return true;
  };
}
