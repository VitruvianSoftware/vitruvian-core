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

/**
 * Milliseconds a Retry-After header asks to wait (see parseRetryAfterSeconds);
 * 0 when absent, malformed or past.
 * @param {string|number|undefined|null} raw
 * @param {number} [nowMs] Wall-clock reference for the HTTP-date form.
 * @returns {number}
 */
export function parseRetryAfterMs(raw, nowMs = Date.now()) {
  const seconds = parseRetryAfterSeconds(raw == null ? '' : String(raw), nowMs);
  return seconds === null ? 0 : Math.max(0, seconds * 1000);
}

/**
 * Seconds a Retry-After header asks to wait — delay seconds, or an HTTP date
 * against `nowMs` (negative once past) — rounded up; null when absent or
 * malformed. A numeric-looking text is never read as a date.
 */
export function parseRetryAfterSeconds(value, nowMs) {
  if (typeof value !== 'string' || !value.trim()) return null;
  const text = value.trim();
  if (/^\d+(?:\.\d+)?$/.test(text)) {
    const seconds = Number(text);
    return Number.isFinite(seconds) ? Math.ceil(seconds) : null;
  }
  // HTTP dates include a named weekday or month.
  if (!/[a-z]/i.test(text)) return null;
  const deadline = Date.parse(text);
  return Number.isFinite(deadline) && Number.isFinite(nowMs)
    ? Math.ceil((deadline - nowMs) / 1000)
    : null;
}
