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
 * Tracking helpers the satellites, flights and military layers share.
 * @module data/layerTracking
 */

/** Dispatch a window event, a no-op where there is no window. */
export function emitWindowEvent(type, detail) {
  if (
    typeof window === 'undefined' ||
    !window.dispatchEvent ||
    typeof CustomEvent === 'undefined'
  )
    return;
  window.dispatchEvent(new CustomEvent(type, { detail }));
}

/**
 * The pending tracking restore on a layer's state: `apply()` tracks the
 * pending subject once `canApply(pending)` holds and no newer tracking intent
 * came in, returning what `track(pending)` returns (false when not applied);
 * `cancel()` drops it and invalidates any restore already under way.
 *
 * Reads and writes `state._pendingTrackingRestore` and
 * `state._trackingIntentGeneration`.
 * @param {{
 *   state: object,
 *   canApply: (pending: object) => boolean,
 *   track: (pending: object) => boolean,
 * }} options
 */
export function createTrackingRestore({ state, canApply, track }) {
  return {
    apply() {
      const pending = state._pendingTrackingRestore;
      if (
        !pending ||
        pending.generation !== state._trackingIntentGeneration ||
        !canApply(pending)
      )
        return false;
      state._pendingTrackingRestore = null;
      return track(pending);
    },
    cancel() {
      state._trackingIntentGeneration += 1;
      state._pendingTrackingRestore = null;
    },
  };
}
