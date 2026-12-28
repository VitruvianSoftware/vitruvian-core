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
 * @module userTiming
 * @description The switch for the User Timing measures the globe takes of its own
 * work: the detection overlay's phases (`detection:*`,
 * data/detectionPhases.js) and the wildlife layer's camera work
 * (`wildlife-sightings:*`, layers/wildlifeSightings/performance.js). They are
 * off by default, costing a boolean check each; an app turns them on for a
 * performance trace with `useUserTimingTimeline(performance, until)` and off again
 * with `useUserTimingTimeline(null)`, which clears what they left in the
 * timeline. A thread's switch is its own: a worker turns on its own.
 */
import { useDetectionPhaseTimeline } from './data/detectionPhases.js';
import { useWildlifeTimeline } from './layers/wildlifeSightings/performance.js';

export { useDetectionPhaseTimeline, useWildlifeTimeline };

/**
 * Take these measures into `next` (a page's or worker's `performance`), or
 * none (null, the default), until `until` on `next.now()`: past it they stop
 * and are cleared by themselves. The same timeline again only moves the end.
 * @param {Performance|null} next
 * @param {number} [until]
 */
export function useUserTimingTimeline(next, until = Infinity) {
  useDetectionPhaseTimeline(next, until);
  useWildlifeTimeline(next, until);
}
