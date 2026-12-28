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
 * The response header in which a camera source that sets `framesCarryTime`
 * gives each frame's capture time, in milliseconds since the epoch.
 */
export const CCTV_FRAME_TIME_HEADER = 'X-CCTV-Frame-Time';

/** The latest time a Date can hold. */
export const MAX_TIME_MS = 8.64e15;

/** A frame-time header's value as epoch ms, or null when absent or malformed. */
export function cctvFrameTimeMs(value) {
  const text = String(value ?? '').trim();
  if (!/^\d{1,16}$/.test(text)) return null;
  const ms = Number(text);
  return ms > 0 && ms <= MAX_TIME_MS ? ms : null;
}
