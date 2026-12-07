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

import { defineStore } from 'pinia';
import { ref, shallowRef } from 'vue';

/**
 * Smart Layers UI state for the Data Layers panel switch and `AUTO` chips.
 * Owned by `createSmartLayersPresenter` (`src/ui/smartLayersPresenter.js`).
 */
export const useSmartLayersStore = defineStore('gev-smart-layers', () => {
  const available = ref(false);
  const enabled = ref(false);
  const autoIds = shallowRef(new Set());

  let actions = null;
  let token = 0;

  function connect(nextActions) {
    actions = nextActions || null;
    token += 1;
    available.value = Boolean(actions);
    if (!actions) {
      enabled.value = false;
      autoIds.value = new Set();
    }
    return token;
  }

  function detach(ownerToken) {
    if (ownerToken !== token) return;
    actions = null;
    available.value = false;
    enabled.value = false;
    autoIds.value = new Set();
  }

  function publish({ enabled: nextEnabled, autoActiveIds }) {
    enabled.value = Boolean(nextEnabled);
    autoIds.value = new Set(autoActiveIds || []);
  }

  function setEnabled(next) {
    actions?.setEnabled?.(Boolean(next));
  }

  function pin(layerId) {
    return actions?.pin?.(layerId);
  }

  return {
    available,
    enabled,
    autoIds,
    connect,
    detach,
    publish,
    setEnabled,
    pin,
  };
});
