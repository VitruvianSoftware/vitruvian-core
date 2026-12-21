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
 * A layer's clock: the time it reads and the timers it sets.
 *
 * A layer that takes one (`parts.clock`) reads its time and sets its timers
 * through it, so a host can run the layer as of another moment: one that
 * takes the answers it polled for later than they came, say. A layer given
 * none uses `realClock`, the page's own clocks and timers, read when called,
 * so a test's fake timers drive it as they drive the page.
 *
 * @typedef {object} LayerClock
 * @property {() => number} wall Unix ms.
 * @property {() => number} mono Monotonic ms, as `performance.now()`.
 * @property {(run: Function, ms: number) => unknown} timeout Run `run` once
 *   after `ms`; returns an id for `clear`.
 * @property {(id: unknown) => void} clear Cancel a `timeout`.
 */

/** @type {LayerClock} The page's own clocks and timers. */
export const realClock = Object.freeze({
  wall: () => Date.now(),
  mono: () => performance.now(),
  timeout: (run, ms) => setTimeout(run, ms),
  clear: (id) => clearTimeout(id),
});

/**
 * A layer's `afterTakes` when its host gives none: the job runs at once.
 * @param {() => void} job
 */
export function runAtOnce(job) {
  job();
}
