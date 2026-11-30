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
 * The smallest viewer the voice action runner starts with: a clock, a canvas
 * and a camera that accept listeners and never call them. `overrides` replace
 * whole members, so a test that needs a richer scene or camera passes it.
 */
export function fakeVoiceViewer(overrides = {}) {
  return {
    clock: { onTick: { addEventListener: () => () => {} } },
    scene: { canvas: { addEventListener() {}, removeEventListener() {} } },
    camera: { moveEnd: { addEventListener() {} } },
    ...overrides,
  };
}

/** A layer manager holding `entries` (`[[id, { module }]]`), with the visibility-intent API. */
export function fakeVoiceManager(entries = [], overrides = {}) {
  return withVisibilityIntent({
    layers: new Map(entries),
    getAll: () => [],
    ...overrides,
  });
}

/**
 * Gives a fake manager that only has `setEnabled` the intent API the runner
 * calls: the change runs at once and has no intent epoch to wait for.
 */
export function withVisibilityIntent(manager) {
  if (
    typeof manager.setEnabled === 'function' &&
    typeof manager._setEnabledWithIntent !== 'function'
  ) {
    manager._setEnabledWithIntent = (layerId, enabled, options) => ({
      promise: (async () => manager.setEnabled(layerId, enabled, options))(),
    });
  }
  manager._waitForVisibilityIntent ??= async () => null;
  return manager;
}

/** The browser timers the runner reads from `window`, for Node. */
export function installVoiceWindow() {
  globalThis.window = globalThis.window || {
    clearTimeout,
    setTimeout,
    requestIdleCallback: null,
  };
}
