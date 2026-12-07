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
import { markRaw, shallowRef } from 'vue';
import { presented } from './presented.js';

/**
 * The Space Missions panel as its views render it. The Space Missions layer
 * publishes its roster and selected mission here, and SpaceMissionsControls
 * publishes whether the layer is on. Nothing here belongs to Context.
 */
export const useSpaceMissionsStore = defineStore('gev-space-missions', () => {
  /** Whether the Space Missions layer is on or starting. */
  const enabled = shallowRef(false);

  /** @param {boolean} next Whether the layer is on or starting. */
  function setEnabled(next) {
    enabled.value = Boolean(next);
  }

  /** The roster; null until the layer first presents it. */
  const roster = shallowRef(null);

  /** The selected space mission; null while none is selected. */
  const mission = shallowRef(null);

  /**
   * @param {?{roster: ?object, mission: ?object}} next The layer's view. The
   *   layer keeps an unchanged roster's object, which re-renders nothing.
   */
  function publish(next) {
    roster.value = next?.roster ? markRaw(next.roster) : null;
    mission.value = next?.mission ? markRaw(next.mission) : null;
  }

  /** The Space Missions layer whose panel commands the components call. */
  const [layer, connect] = presented();

  /** The roster entry of a mission, by id; null when it is not listed. */
  function missionEntry(id) {
    return (
      roster.value?.entries?.find((item) => item.id === String(id)) ?? null
    );
  }

  /** Whether a mission can open now: it is in the roster and the layer can select it. */
  function canSelectMission(id) {
    return Boolean(missionEntry(id) && layer.value?.selectMissionAt);
  }

  /**
   * Select a listed mission, by id.
   * @returns {boolean} Whether it was listed and the layer could select it.
   */
  function selectMissionById(id, options) {
    if (!canSelectMission(id)) return false;
    layer.value.selectMissionAt(missionEntry(id).index, options);
    return true;
  }

  return {
    enabled,
    setEnabled,
    roster,
    mission,
    publish,
    layer,
    connect,
    missionEntry,
    canSelectMission,
    selectMissionById,
  };
});
