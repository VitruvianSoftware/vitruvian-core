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
 * What a Directions run shows in Context ▸ Runs (DirectionsRunPanel.vue),
 * worked out here from the Directions layer's snapshot (`getSnapshot()`) so
 * the panel itself only draws: the routing status or its failure, the
 * route's summary, its numbered turns and FLY. From, To and Travel are the
 * run's Setup (src/app/directionsWorkflow.js).
 */
import {
  directionsRowControls,
  directionsStats,
  directionsStepList,
} from '../layers/directions/index.js';
import { t } from '../i18n/index.js';
import { translateFeedError } from './statusText.js';

/**
 * What the run panel shows, or null while Directions is off. Pure.
 * @param {?object} state The layer's snapshot.
 * @returns {?{status: ?string, error: boolean, summary: ?string,
 *   steps: ?object, fly: object}}
 */
export function directionsRunView(state) {
  if (!state?.enabled) return null;
  const fly = directionsRowControls(state).chips.find(
    (chip) => chip.id === 'fly',
  );
  const routing = state.status === 'routing';
  const failed = state.status === 'error';
  let status = null;
  if (routing) status = t('Routing…');
  else if (failed) {
    const error = directionsStats(state).error;
    status = translateFeedError(error) || t(error);
  }
  return {
    status,
    error: failed,
    summary: state.route && !routing ? directionsStats(state).coverage : null,
    steps: directionsStepList({
      route: state.route,
      selectedStep: state.selectedStep ?? null,
      flightStep: state.flightStep ?? null,
    }),
    fly: {
      label: fly.label,
      title: fly.title,
      disabled: Boolean(fly.disabled),
      busy: Boolean(fly.busy),
      params: fly.params,
    },
  };
}
