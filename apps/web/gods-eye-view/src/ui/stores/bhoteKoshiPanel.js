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
import { computed, shallowRef } from 'vue';
import { presented } from './presented.js';

/**
 * The Bhote Koshi event's reconstruction panel as its view renders it. The
 * event layer (src/data/bhoteKoshiEvent.js) presents each control's state
 * and the field reports; the view sends clicks and slider moves back to the
 * connected controls.
 */
export const useBhoteKoshiPanelStore = defineStore(
  'gev-bhote-koshi-panel',
  () => {
    /**
     * `{owner, sceneBeat, refs, beforeDate, afterDate, reports}`, or null while
     * the event layer is off. Each entry of `refs` holds one control's
     * `textContent`, `hidden`, `disabled`, `value` and `attributes`; the
     * cinematic button's also holds `pressed`.
     */
    const [panel, publish] = presented();
    const hiddenOwner = shallowRef(null);
    const visiblePanel = computed(() =>
      panel.value?.owner !== hiddenOwner.value ? panel.value : null,
    );

    /** The controls the panel's buttons, sliders and reports call. */
    const [controls, setControls] = presented();

    /** @param {?object} next The controls, or null to disconnect. */
    function connect(next) {
      hiddenOwner.value = null;
      setControls(next);
    }

    function leaveView(owner) {
      if (!owner || visiblePanel.value?.owner !== owner) return false;
      hiddenOwner.value = owner;
      return true;
    }

    function showView(owner) {
      if (owner && panel.value?.owner === owner && hiddenOwner.value === owner)
        hiddenOwner.value = null;
    }

    return {
      panel,
      visiblePanel,
      publish,
      controls,
      connect,
      leaveView,
      showView,
    };
  },
);
